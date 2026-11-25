use serde_json::{json, Value};
use std::time::{Duration, Instant};

const MAX_SAMPLE_AGE: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(crate) struct Performance {
    tps: Option<(f64, Instant)>,
    low_streak: u8,
}

impl Performance {
    pub(crate) fn observe(&mut self, line: &str, now: Instant) {
        if !line.contains("TPS from last 1m, 5m, 15m: ") {
            return;
        }
        let mut clean = String::new();
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match c {
                '\x1b' if chars.as_str().starts_with('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                '§' => {
                    chars.next();
                }
                _ => clean.push(c),
            }
        }
        let message = clean
            .split_once("]: ")
            .map_or(clean.as_str(), |(_, text)| text);
        let Some((first, rest)) = message
            .strip_prefix("TPS from last 1m, 5m, 15m: ")
            .and_then(|values| values.split_once(','))
        else {
            return;
        };
        if rest.split(',').count() != 2 {
            return;
        }
        let Ok(tps) = first.trim().trim_start_matches('*').parse::<f64>() else {
            return;
        };
        if !(0.0..=20.0).contains(&tps) {
            return;
        }
        if self
            .tps
            .is_none_or(|(_, time)| now.saturating_duration_since(time) >= MAX_SAMPLE_AGE)
            || tps >= 15.0
        {
            self.low_streak = 0;
        }
        if tps < 15.0 {
            self.low_streak = self.low_streak.saturating_add(1);
        }
        self.tps = Some((tps, now));
    }

    pub(crate) fn snapshot(&self, now: Instant) -> Value {
        match self.tps {
            Some((tps, time)) if now.saturating_duration_since(time) < MAX_SAMPLE_AGE => {
                json!({"tps": tps, "lowTps": self.low_streak >= 3})
            }
            _ => Value::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_tps_requires_three_valid_reports_and_expires() {
        let mut performance = Performance::default();
        let now = Instant::now();
        performance.observe(
            "[Server/INFO]: <owner> TPS from last 1m, 5m, 15m: 2, 3, 4",
            now,
        );
        assert!(performance.snapshot(now).is_null());
        let report = "[Server/INFO]: TPS from last 1m, 5m, 15m: \x1b[31m§c14.2\x1b[0m, 18, 19";
        for _ in 0..2 {
            performance.observe(report, now);
        }
        assert_eq!(performance.snapshot(now)["lowTps"], false);
        performance.observe(report, now);
        assert_eq!(performance.snapshot(now), json!({"tps":14.2,"lowTps":true}));
        assert!(performance.snapshot(now + MAX_SAMPLE_AGE).is_null());
        performance.observe("TPS from last 1m, 5m, 15m: *20.0, 18, 19", now);
        assert_eq!(performance.snapshot(now)["lowTps"], false);
    }
}
