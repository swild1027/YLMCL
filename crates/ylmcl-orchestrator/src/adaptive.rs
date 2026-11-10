//! The optional concurrency guardrail.
//!
//! There are two guardrails over the same controller:
//!
//! * `guarded()` starts at 128 and caps at 128. It can halve on evidence but
//!   can never climb back above the measured sweet spot.
//! * `default()` is the experimental `auto` profile: it starts at 128 and may
//!   climb to 256 when the measured sliding average keeps rising.
//!
//! Both only react to evidence: a window with at least three retry/failure
//! signals or a retry rate above five percent halves the level and starts a
//! cooldown, while a rising sliding-average throughput raises it by 16 (by 32
//! for the first ramp after a backoff). Neither ever settles, and neither
//! reverts on a single noisy window.

use std::time::Duration;

const MIN_WINDOW_DOWNLOADS: u64 = 8;
const MIN_WINDOW_BYTES: u64 = 1_000_000;
const RAMP_STEP: usize = 16;
const BACKOFF_RAMP_STEP: usize = 32;
const RAMP_RISE_PPM: u64 = 10_000;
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
            initial: 128,
            min: 1,
            max: 256,
            window: Duration::from_secs(4),
        }
    }
}

impl AdaptiveConfig {
    /// The default profile when the caller does not ask for a level: start at
    /// 128 and only ever go down. The ceiling equals the start because fixed
    /// 256 measured slower than fixed 128 on the reference machine.
    pub fn guarded() -> Self {
        Self {
            initial: 128,
            min: 1,
            max: 128,
            window: Duration::from_secs(4),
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
    /// The sliding average kept rising without retries.
    Ramp,
    /// Retries or failures forced the level down and started a cooldown.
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
        self.downloads >= MIN_WINDOW_DOWNLOADS
            && self.bytes >= MIN_WINDOW_BYTES
            && self.download_nanos > 0
    }

    fn pressure(&self) -> u64 {
        self.retries.saturating_add(self.failures)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConcurrencyDecision {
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

pub struct AdaptiveController {
    config: AdaptiveConfig,
    level: usize,
    average_bps: Option<u64>,
    cooldown: Duration,
    windows: usize,
    ramp_step: usize,
}

impl AdaptiveController {
    pub fn new(config: AdaptiveConfig) -> Self {
        let config = config.normalized();
        Self {
            level: config.initial,
            average_bps: None,
            cooldown: Duration::ZERO,
            windows: 0,
            ramp_step: RAMP_STEP,
            config,
        }
    }

    pub fn level(&self) -> usize {
        self.level
    }

    pub fn window(&self) -> Duration {
        self.config.window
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
        if enough_signal && (pressure >= PRESSURE_SIGNALS || retry_rate > RETRY_RATE_LIMIT_PPM) {
            self.windows += 1;
            let next = (from / 2).max(self.config.min);
            self.level = next;
            self.cooldown = BACKOFF_COOLDOWN;
            self.average_bps = None;
            self.ramp_step = BACKOFF_RAMP_STEP;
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

        if !enough_signal || self.cooldown > Duration::ZERO {
            return None;
        }
        if pressure > 0 {
            // Tolerate light pressure without learning from a noisy window.
            return None;
        }
        self.windows += 1;

        let previous = self.average_bps;
        self.average_bps = Some(match previous {
            Some(value) => (value.saturating_mul(3) + throughput) / 4,
            None => throughput,
        });

        let previous = previous?;
        let average = self.average_bps.unwrap_or(throughput);
        let rising =
            average as u128 * 1_000_000 > previous as u128 * (1_000_000 + RAMP_RISE_PPM) as u128;
        if rising && from < self.config.max {
            let step = self.ramp_step;
            self.ramp_step = RAMP_STEP;
            let next = (from + step).min(self.config.max);
            self.level = next;
            return Some(self.decision(
                from,
                next,
                ConcurrencyAction::Ramp,
                format!(
                    "no retries and the sliding average rose from {} to {} B/s; raising {} -> {}",
                    previous, average, from, next
                ),
                metrics,
                throughput,
                retry_rate,
                local_share,
            ));
        }
        None
    }

    pub fn finalize(self) -> ConcurrencyReport {
        let note = if self.windows == 0 {
            format!(
                "install finished before a full guardrail window; stayed at {}",
                self.level
            )
        } else {
            format!(
                "install finished after {} window(s) at {}; the guardrail never settles",
                self.windows, self.level
            )
        };
        ConcurrencyReport {
            initial: self.config.initial,
            final_level: self.level,
            note,
            windows: Vec::new(),
        }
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
    use super::*;

    fn metrics(downloads: u64, bytes: u64, attempts: u64, retries: u64) -> WindowMetrics {
        WindowMetrics {
            downloads,
            bytes,
            attempts,
            retries,
            failures: 0,
            local_nanos: 0,
            download_nanos: 4_000_000_000,
            elapsed_nanos: 4_000_000_000,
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
    fn the_guardrail_starts_at_the_fixed_default() {
        let controller = AdaptiveController::new(AdaptiveConfig::default());
        assert_eq!(controller.level(), 128);
        let report = controller.finalize();
        assert_eq!(report.initial, 128);
        assert_eq!(report.final_level, 128);
        assert!(report.note.contains("stayed at 128"));
    }

    #[test]
    fn the_guardrail_never_climbs_above_its_own_ceiling() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::guarded());
        for window in 1..=20u64 {
            assert!(
                controller
                    .observe(&metrics(20, 20_000_000 * window, 20, 0))
                    .is_none(),
                "the guarded profile must never climb"
            );
        }
        assert_eq!(controller.level(), 128);
        let report = controller.finalize();
        assert_eq!(report.final_level, 128);
    }

    #[test]
    fn ramps_by_sixteen_when_the_sliding_average_keeps_rising() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::default());
        assert!(controller
            .observe(&metrics(20, 20_000_000, 20, 0))
            .is_none());
        let decision = controller.observe(&metrics(24, 30_000_000, 24, 0)).unwrap();
        assert_eq!(decision.action, ConcurrencyAction::Ramp);
        assert_eq!((decision.from, decision.to), (128, 144));
        assert!(decision.reason.contains("sliding average"));
    }

    #[test]
    fn a_single_retry_or_failure_does_not_halve() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::default());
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
        let mut controller = AdaptiveController::new(AdaptiveConfig::default());
        let decision = controller.observe(&metrics(20, 20_000_000, 20, 3)).unwrap();
        assert_eq!(decision.action, ConcurrencyAction::Backoff);
        assert_eq!((decision.from, decision.to), (128, 64));
        assert!(decision.reason.contains("cooling down"));
    }

    #[test]
    fn a_retry_rate_above_five_percent_halves_even_below_three_signals() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::default());
        let decision = controller.observe(&metrics(20, 20_000_000, 20, 2)).unwrap();
        assert_eq!(decision.action, ConcurrencyAction::Backoff);
        assert_eq!((decision.from, decision.to), (128, 64));
    }

    #[test]
    fn a_noisy_window_without_enough_signal_does_not_halve() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::default());
        assert!(controller.observe(&metrics(2, 100_000, 2, 10)).is_none());
        assert_eq!(controller.level(), 128);
    }

    #[test]
    fn the_first_ramp_after_a_backoff_uses_thirty_two() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::default());
        let decision = controller.observe(&metrics(20, 20_000_000, 20, 3)).unwrap();
        assert_eq!((decision.from, decision.to), (128, 64));

        for _ in 0..3 {
            assert!(controller
                .observe(&metrics(20, 60_000_000, 20, 0))
                .is_none());
        }
        let decision = controller
            .observe(&metrics(20, 120_000_000, 20, 0))
            .unwrap();
        assert_eq!(decision.action, ConcurrencyAction::Ramp);
        assert_eq!((decision.from, decision.to), (64, 96));
        assert_eq!(controller.ramp_step, RAMP_STEP);
    }

    #[test]
    fn the_final_level_is_the_last_effective_level_not_a_settlement() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::default());
        assert!(controller
            .observe(&metrics(20, 20_000_000, 20, 0))
            .is_none());
        controller.observe(&metrics(24, 30_000_000, 24, 0)).unwrap();
        let report = controller.finalize();
        assert_eq!(report.initial, 128);
        assert_eq!(report.final_level, 144);
        assert!(report.note.contains("144"));
        assert!(report.note.contains("never settles"));
    }

    #[test]
    fn ignores_a_window_with_too_little_data() {
        let mut controller = AdaptiveController::new(AdaptiveConfig::default());
        assert!(controller.observe(&metrics(2, 100_000, 2, 0)).is_none());
        assert_eq!(controller.level(), 128);
    }

    #[test]
    fn a_fixed_report_keeps_the_level() {
        let report = ConcurrencyReport::fixed(64, "fixed by configuration");
        assert_eq!(report.final_level, 64);
        assert!(report.note.contains("fixed"));
    }

    #[test]
    fn the_same_windows_produce_the_same_decision_sequence() {
        let windows = [
            metrics(20, 20_000_000, 20, 0),
            metrics(24, 30_000_000, 24, 0),
            metrics(30, 31_000_000, 30, 1),
        ];
        let run = || {
            let mut controller = AdaptiveController::new(AdaptiveConfig::default());
            windows
                .iter()
                .filter_map(|window| controller.observe(window))
                .map(|decision| (decision.from, decision.to, decision.action, decision.reason))
                .collect::<Vec<_>>()
        };
        assert_eq!(run(), run());
    }
}
