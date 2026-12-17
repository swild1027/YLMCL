//! Per-origin concurrency guardrail. Both profiles begin at the 16-request
//! budget selected by the controlled cold-cache sweep. Guarded can recover
//! within 128; Auto can explore 256 while throughput and queued demand support
//! it. The service-wide ceiling is a separate admission limit.

use std::time::Duration;

const MIN_WINDOW_BYTES: u64 = 64 * 1024;
const PROBE_GAIN_PERCENT: u128 = 110;
const CLEAR_PROBE_GAIN_PERCENT: u128 = 125;
const PRESSURE_SIGNALS: u64 = 3;
const RETRY_RATE_LIMIT_PPM: u64 = 50_000;
const BACKOFF_COOLDOWN: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdaptiveConfig {
    pub initial: usize,
    pub min: usize,
    pub max: usize,
    pub window: Duration,
}

impl Default for AdaptiveConfig {
    /// The experimental `auto` profile: it may climb to 256.
    fn default() -> Self {
        Self {
            initial: 16,
            min: 1,
            max: 256,
            window: Duration::from_secs(1),
        }
    }
}

impl AdaptiveConfig {
    /// A conservative origin start with room to recover within the guarded ceiling.
    pub fn guarded() -> Self {
        Self {
            initial: 16,
            min: 1,
            max: 128,
            window: Duration::from_secs(1),
        }
    }

    fn normalized(&self) -> Self {
        let max = self.max.max(1);
        let min = self.min.clamp(1, max);
        let initial = self.initial.clamp(min, max);
        Self {
            initial,
            min,
            max,
            window: self.window.max(Duration::from_millis(200)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcurrencyAction {
    /// Queued demand starts a trial of a larger origin budget.
    Ramp,
    /// Pressure or an unsuccessful trial restores a smaller budget.
    Backoff,
}

impl ConcurrencyAction {
    pub fn name(self) -> &'static str {
        match self {
            Self::Ramp => "ramp",
            Self::Backoff => "backoff",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowMetrics {
    /// Pending requests for this origin at the sampling boundary.
    pub queued_requests: usize,
    /// The shared byte limiter delayed traffic during this window.
    pub rate_limited: bool,
    pub downloads: u64,
    pub bytes: u64,
    pub attempts: u64,
    pub retries: u64,
    /// Files whose download failed in this window. A failure is retry pressure
    /// even when the transport never produced an attempt.
    pub failures: u64,
    pub local_nanos: u64,
    /// Sum of completed downloads' individual transfer times for diagnostics.
    pub download_nanos: u64,
    /// Wall time over which the transport byte counter was sampled.
    pub elapsed_nanos: u64,
}

impl WindowMetrics {
    pub fn throughput_bps(&self) -> u64 {
        if self.elapsed_nanos == 0 {
            return 0;
        }
        ((self.bytes as u128 * 1_000_000_000) / self.elapsed_nanos as u128) as u64
    }

    pub fn retry_rate_ppm(&self) -> u64 {
        let pressure = self.retries.saturating_add(self.failures);
        if pressure == 0 {
            return 0;
        }
        let denominator = self.attempts.max(self.failures).max(1);
        (pressure * 1_000_000) / denominator
    }

    pub fn local_share_ppm(&self) -> u64 {
        if self.elapsed_nanos == 0 {
            return 0;
        }
        (self.local_nanos.min(self.elapsed_nanos) * 1_000_000) / self.elapsed_nanos
    }

    fn has_enough_signal(&self) -> bool {
        (self.bytes >= MIN_WINDOW_BYTES || self.downloads >= 8)
            && self.bytes > 0
            && self.elapsed_nanos > 0
    }

    fn pressure(&self) -> u64 {
        self.retries.saturating_add(self.failures)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConcurrencyDecision {
    pub origin: String,
    pub from: usize,
    pub to: usize,
    pub action: ConcurrencyAction,
    pub reason: String,
    pub metrics: WindowMetrics,
    pub throughput_bps: u64,
    pub retry_rate_ppm: u64,
    pub local_share_ppm: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConcurrencyReport {
    pub initial: usize,
    pub final_level: usize,
    /// Why the run ended at this level. This is not a settlement: no level is
    /// final while the install is still running.
    pub note: String,
    pub windows: Vec<ConcurrencyDecision>,
}

impl ConcurrencyReport {
    pub fn fixed(level: usize, note: impl Into<String>) -> Self {
        let level = level.max(1);
        Self {
            initial: level,
            final_level: level,
            note: note.into(),
            windows: Vec::new(),
        }
    }
}

struct Probe {
    level: usize,
    baseline_bps: u64,
    bytes: u64,
    elapsed_nanos: u64,
    windows: u8,
}

pub struct AdaptiveController {
    config: AdaptiveConfig,
    level: usize,
    /// Last validated level and throughput while a larger budget is on trial.
    probe: Option<Probe>,
    probe_delay: Duration,
    cooldown: Duration,
}

impl AdaptiveController {
    pub fn new(config: AdaptiveConfig) -> Self {
        let config = config.normalized();
        Self {
            level: config.initial,
            probe: None,
            probe_delay: Duration::from_secs(2),
            cooldown: Duration::ZERO,

            config,
        }
    }

    pub fn level(&self) -> usize {
        self.level
    }

    pub fn window(&self) -> Duration {
        self.config.window
    }

    /// A short sample may confirm clear gains. Marginal results keep the
    /// normal observation window, including the time spent filling new slots.
    pub(crate) fn can_sample_early(&self, bytes: u64, elapsed: Duration) -> bool {
        if !self.cooldown.is_zero() || elapsed.is_zero() {
            return false;
        }
        self.probe
            .as_ref()
            .map_or(self.level < self.config.max, |p| {
                let rate = (p.bytes as u128 + bytes as u128) * 1_000_000_000
                    / (p.elapsed_nanos as u128 + elapsed.as_nanos());
                rate * 100 >= p.baseline_bps as u128 * CLEAR_PROBE_GAIN_PERCENT
            })
    }

    pub fn observe(&mut self, metrics: &WindowMetrics) -> Option<ConcurrencyDecision> {
        let from = self.level;
        let throughput = metrics.throughput_bps();
        let retry_rate = metrics.retry_rate_ppm();
        let local_share = metrics.local_share_ppm();
        let wall = Duration::from_nanos(metrics.elapsed_nanos);
        self.cooldown = self.cooldown.saturating_sub(wall);

        let pressure = metrics.pressure();
        let enough_signal = metrics.has_enough_signal();
        // A single retry or a single failure is noise, and a tiny window cannot
        // justify halving the whole install. Require both evidence and signal.
        if pressure >= PRESSURE_SIGNALS || (enough_signal && retry_rate > RETRY_RATE_LIMIT_PPM) {
            let next = (from / 2).max(self.config.min);
            self.level = next;
            self.cooldown = BACKOFF_COOLDOWN;
            self.probe = None;
            return Some(self.decision(
                from,
                next,
                ConcurrencyAction::Backoff,
                format!(
                    "{} retry/failure signal(s) at {} (retry rate {}%); halving to {} and cooling down for {}s",
                    pressure,
                    from,
                    ppm_percent(retry_rate),
                    next,
                    BACKOFF_COOLDOWN.as_secs()
                ),
                metrics,
                throughput,
                retry_rate,
                local_share,
            ));
        }

        if metrics.rate_limited {
            if let Some(probe) = self.probe.take() {
                self.level = probe.level;
                self.cooldown = Duration::from_secs(2);
                return Some(self.decision(
                    from,
                    probe.level,
                    ConcurrencyAction::Backoff,
                    "trial hit the shared byte limit; restoring the validated budget".into(),
                    metrics,
                    throughput,
                    retry_rate,
                    local_share,
                ));
            }
            return None;
        }
        if metrics.queued_requests == 0 && metrics.bytes == 0 && metrics.downloads == 0 {
            if let Some(probe) = self.probe.take() {
                self.level = probe.level;
                return Some(self.decision(
                    from,
                    probe.level,
                    ConcurrencyAction::Backoff,
                    "origin became idle before the trial could be validated".into(),
                    metrics,
                    throughput,
                    retry_rate,
                    local_share,
                ));
            }
            return None;
        }
        if pressure > 0 {
            if let Some(probe) = self.probe.take() {
                self.level = probe.level;
                self.cooldown = Duration::from_secs(2);
                return Some(self.decision(
                    from,
                    probe.level,
                    ConcurrencyAction::Backoff,
                    "trial encountered retry/failure noise; restoring the validated budget".into(),
                    metrics,
                    throughput,
                    retry_rate,
                    local_share,
                ));
            }
            return None;
        }
        if self.cooldown > Duration::ZERO {
            return None;
        }
        if let Some(mut probe) = self.probe.take() {
            probe.bytes = probe.bytes.saturating_add(metrics.bytes);
            probe.elapsed_nanos = probe.elapsed_nanos.saturating_add(metrics.elapsed_nanos);
            probe.windows += 1;
            let measured = probe.bytes as u128 * 1_000_000_000 / probe.elapsed_nanos as u128;
            // A clear gain can progress immediately. Marginal or noisy samples
            // get two complete windows, normalized by their actual wall time.
            if probe.windows < 2
                && measured * 100 < probe.baseline_bps as u128 * CLEAR_PROBE_GAIN_PERCENT
            {
                self.probe = Some(probe);
                return None;
            }
            if measured * 100 < probe.baseline_bps as u128 * PROBE_GAIN_PERCENT {
                self.level = probe.level;
                self.cooldown = self.probe_delay;
                self.probe_delay = (self.probe_delay * 2).min(Duration::from_secs(30));
                return Some(
                    self.decision(
                        from,
                        probe.level,
                        ConcurrencyAction::Backoff,
                        "trial did not improve throughput by 10%; restoring the validated budget"
                            .into(),
                        metrics,
                        throughput,
                        retry_rate,
                        local_share,
                    ),
                );
            }
            self.probe_delay = Duration::from_secs(2);
        }
        if !enough_signal || metrics.queued_requests == 0 || from >= self.config.max {
            return None;
        }
        let next = from.saturating_mul(2).min(self.config.max);
        self.probe = Some(Probe {
            level: from,
            baseline_bps: throughput,
            bytes: 0,
            elapsed_nanos: 0,
            windows: 0,
        });
        self.level = next;
        Some(self.decision(from, next, ConcurrencyAction::Ramp,
            "queued demand: trial a larger budget, retain it only with measured throughput gain".into(),
            metrics, throughput, retry_rate, local_share))
    }

    #[allow(clippy::too_many_arguments)]
    fn decision(
        &self,
        from: usize,
        to: usize,
        action: ConcurrencyAction,
        reason: String,
        metrics: &WindowMetrics,
        throughput: u64,
        retry_rate: u64,
        local_share: u64,
    ) -> ConcurrencyDecision {
        ConcurrencyDecision {
            origin: String::new(),
            from,
            to,
            action,
            reason,
            metrics: *metrics,
            throughput_bps: throughput,
            retry_rate_ppm: retry_rate,
            local_share_ppm: local_share,
        }
    }
}

pub fn ppm_percent(ppm: u64) -> String {
    let whole = ppm / 10_000;
    let hundredths = (ppm % 10_000) / 100;
    format!("{whole}.{hundredths:02}")
}

#[cfg(test)]
mod tests {
    fn algorithm_profile() -> super::AdaptiveConfig {
        super::AdaptiveConfig {
            initial: 128,
            ..Default::default()
        }
    }
    use super::*;

    fn metrics(downloads: u64, bytes: u64, attempts: u64, retries: u64) -> WindowMetrics {
        WindowMetrics {
            queued_requests: 128,
            rate_limited: false,
            downloads,
            bytes,
            attempts,
            retries,
            failures: 0,
            local_nanos: 0,
            download_nanos: 4_000_000_000,
            elapsed_nanos: 1_000_000_000,
        }
    }

    #[test]
    fn throughput_uses_wall_time_for_overlapping_and_unfinished_transfers() {
        let mut window = metrics(8, 8_000_000, 8, 0);
        window.elapsed_nanos = 2_000_000_000;
        window.download_nanos = 32_000_000_000;
        assert_eq!(window.throughput_bps(), 4_000_000);
        window.downloads = 0;
        window.download_nanos = 0;
        assert_eq!(window.throughput_bps(), 4_000_000);
    }

    #[test]
    fn default_profiles_start_at_the_measured_origin_budget() {
        let controller = AdaptiveController::new(AdaptiveConfig::default());
        assert_eq!(controller.level(), 16);
        assert_eq!(AdaptiveConfig::guarded().initial, 16);
    }

    #[test]
    fn short_windows_need_clear_evidence_and_cannot_override_backoff() {
        let mut c = AdaptiveController::new(AdaptiveConfig::guarded());
        let short = Duration::from_millis(400);
        assert!(c.can_sample_early(8_000_000, short));
        c.observe(&metrics(16, 20_000_000, 16, 0)).unwrap();
        assert_eq!(c.level(), 32);
        assert!(!c.can_sample_early(8_000_000, short));
        assert!(c.can_sample_early(10_000_000, short));
        c.observe(&metrics(32, 20_000_000, 32, 0));
        c.observe(&metrics(32, 20_000_000, 32, 0));
        assert_eq!(c.level(), 16);
        assert!(!c.can_sample_early(100_000_000, short));
    }

    #[test]
    fn a_single_retry_or_failure_does_not_halve() {
        let mut controller = AdaptiveController::new(algorithm_profile());
        assert!(controller
            .observe(&metrics(20, 20_000_000, 20, 1))
            .is_none());
        assert_eq!(controller.level(), 128);

        assert!(controller
            .observe(&WindowMetrics {
                failures: 1,
                ..metrics(20, 20_000_000, 20, 0)
            })
            .is_none());
        assert_eq!(controller.level(), 128);
    }

    #[test]
    fn three_pressure_signals_halve_and_cool_down() {
        let mut controller = AdaptiveController::new(algorithm_profile());
        let decision = controller.observe(&metrics(20, 20_000_000, 20, 3)).unwrap();
        assert_eq!(decision.action, ConcurrencyAction::Backoff);
        assert_eq!((decision.from, decision.to), (128, 64));
        assert!(decision.reason.contains("cooling down"));
    }

    #[test]
    fn a_retry_rate_above_five_percent_halves_even_below_three_signals() {
        let mut controller = AdaptiveController::new(algorithm_profile());
        let decision = controller.observe(&metrics(20, 20_000_000, 20, 2)).unwrap();
        assert_eq!(decision.action, ConcurrencyAction::Backoff);
        assert_eq!((decision.from, decision.to), (128, 64));
    }

    #[test]
    fn repeated_server_pressure_backs_off_even_without_large_bodies() {
        let mut controller = AdaptiveController::new(algorithm_profile());
        assert_eq!(
            controller
                .observe(&metrics(2, 100_000, 2, 10))
                .unwrap()
                .action,
            ConcurrencyAction::Backoff
        );
        assert_eq!(controller.level(), 64);
    }

    #[test]
    fn ignores_a_window_with_too_little_data() {
        let mut controller = AdaptiveController::new(algorithm_profile());
        assert!(controller.observe(&metrics(2, 1000, 2, 0)).is_none());
        assert_eq!(controller.level(), 128);
    }

    #[test]
    fn a_fixed_report_keeps_the_level() {
        let report = ConcurrencyReport::fixed(64, "fixed by configuration");
        assert_eq!(report.final_level, 64);
        assert!(report.note.contains("fixed"));
    }

    #[test]
    fn stable_queued_throughput_gets_a_trial_and_plateau_rolls_back() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::guarded());
        let stable = metrics(64, 4_000_000, 64, 0);
        let trial = controller.observe(&stable).unwrap();
        assert_eq!((trial.from, trial.to), (16, 32));
        assert!(controller.observe(&stable).is_none());
        let rollback = controller.observe(&stable).unwrap();
        assert_eq!((rollback.from, rollback.to), (32, 16));
        assert!(rollback.reason.contains("10%"));
        assert!(controller.observe(&stable).is_none());
        assert_eq!(controller.level(), 16);
        assert_eq!(controller.observe(&stable).unwrap().to, 32);
    }

    #[test]
    fn useful_trials_keep_climbing_within_the_origin_ceiling() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::guarded());
        for (bytes, expected) in [(1_000_000, 32), (2_000_000, 64), (4_000_000, 128)] {
            assert_eq!(
                controller.observe(&metrics(64, bytes, 64, 0)).unwrap().to,
                expected
            );
        }
        assert!(controller.observe(&metrics(64, 8_000_000, 64, 0)).is_none());
        assert_eq!(controller.level(), 128);
    }

    #[test]
    fn a_useful_trial_that_drains_the_queue_is_retained_without_another_probe() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::guarded());
        controller.observe(&metrics(64, 4_000_000, 64, 0)).unwrap();
        let drained = WindowMetrics {
            queued_requests: 0,
            ..metrics(96, 6_000_000, 96, 0)
        };
        assert!(controller.observe(&drained).is_none());
        assert_eq!(controller.level(), 32);
    }

    #[test]
    fn opposite_noisy_windows_do_not_validate_a_flat_trial() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::guarded());
        controller.observe(&metrics(64, 1_000_000, 64, 0)).unwrap();
        assert!(controller.observe(&metrics(64, 1_150_000, 64, 0)).is_none());
        assert_eq!(
            controller.observe(&metrics(64, 850_000, 64, 0)).unwrap().to,
            16
        );
    }

    #[test]
    fn light_pressure_cannot_leave_an_unvalidated_trial_running() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::guarded());
        controller.observe(&metrics(64, 1_000_000, 64, 0)).unwrap();
        let rollback = controller.observe(&metrics(64, 1_000_000, 64, 1)).unwrap();
        assert_eq!((rollback.from, rollback.to), (32, 16));
        assert!(rollback.reason.contains("noise"));
    }

    #[test]
    fn sparse_windows_still_finish_an_inflight_trial() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::guarded());
        controller.observe(&metrics(8, 64 * 1024, 8, 0)).unwrap();
        let sparse = metrics(7, 56 * 1024, 7, 0);
        assert!(!sparse.has_enough_signal());
        assert!(controller.observe(&sparse).is_none());
        assert_eq!(controller.observe(&sparse).unwrap().to, 16);
    }

    #[test]
    fn no_demand_or_a_real_rate_wait_prevents_exploration() {
        for (queued_requests, rate_limited) in [(0, false), (32, true)] {
            let mut controller = AdaptiveController::new(AdaptiveConfig::guarded());
            let stable = metrics(64, 4_000_000, 64, 0);
            let limited = WindowMetrics {
                queued_requests,
                rate_limited,
                ..stable
            };
            assert!(controller.observe(&limited).is_none());
            assert_eq!(controller.level(), 16);
            controller.observe(&stable).unwrap();
            if rate_limited {
                assert_eq!(controller.observe(&limited).unwrap().to, 16);
            } else {
                assert!(controller.observe(&limited).is_none());
                assert_eq!(controller.level(), 32);
            }
        }
    }

    #[test]
    fn small_files_can_probe_but_a_pressure_window_cannot() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::guarded());
        assert_eq!(
            controller
                .observe(&metrics(16, 16 * 1024, 16, 0))
                .unwrap()
                .to,
            32
        );
        let decision = controller.observe(&metrics(16, 16 * 1024, 16, 3)).unwrap();
        assert_eq!(decision.action, ConcurrencyAction::Backoff);
        assert_eq!(decision.to, 16);
    }

    #[test]
    fn the_same_windows_produce_the_same_decision_sequence() {
        let windows = [
            metrics(20, 20_000_000, 20, 0),
            metrics(24, 30_000_000, 24, 0),
            metrics(30, 31_000_000, 30, 1),
        ];
        let run = || {
            let mut controller = AdaptiveController::new(algorithm_profile());
            windows
                .iter()
                .filter_map(|window| controller.observe(window))
                .map(|decision| (decision.from, decision.to, decision.action, decision.reason))
                .collect::<Vec<_>>()
        };
        assert_eq!(run(), run());
    }
}
