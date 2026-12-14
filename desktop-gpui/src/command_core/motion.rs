//! Three independent clusters. No server state or event payloads enter
//! these functions. Time is active presentation time, not wall-clock time.
const COUNT: usize = 19;
const REST: [f32; 2] = [34., 27.];

#[derive(Clone)]
pub(super) struct Motion {
    clock: f64,
    pub angle: [f32; 2],
    target: [f32; 2],
    strikes: [f64; COUNT],
    last_strike: f64,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            clock: 0.,
            angle: REST,
            target: REST,
            strikes: [-5.; COUNT],
            last_strike: -5.,
        }
    }
}

impl Motion {
    pub fn aim(&mut self, dx: f32, dy: f32, close: bool) {
        // Keep movement subtle at the far end of the console. Orthogonal
        // components can never leave the three visible faces of the block.
        let strength = if close {
            1.15
        } else {
            let radius = dx * dx + dy * dy;
            0.38 / (0.5 + radius).sqrt() + 0.63 * (-0.34 * radius).exp()
        };
        self.target = [
            REST[0] + (dx * strength).clamp(-0.81, 1.) * 16.,
            REST[1] - (dy * strength).clamp(-1., 0.83) * 8.,
        ];
    }
    pub fn moving(&self) -> bool {
        self.angle
            .into_iter()
            .zip(self.target)
            .any(|(a, b)| (a - b).abs() > 0.035)
    }
    pub fn responding(&self) -> bool {
        self.clock - self.last_strike < 0.7
    }
    pub fn step(&mut self, delta: f64) {
        // Avoid catching up after suspension or a modal window.
        let dt = delta.clamp(0., 0.19);
        self.clock += dt;
        let mix = 1. - (-dt as f32 * 15.).exp();
        for (a, t) in self.angle.iter_mut().zip(self.target) {
            *a += mix * (t - *a);
            if (*a - t).abs() < 0.035 {
                *a = t;
            }
        }
    }
    pub fn pulse(&mut self, mut seed: u64) {
        if self.clock - self.last_strike < 0.21 {
            return;
        }
        self.last_strike = self.clock;
        for (base, n) in [(0, 7), (7, 7), (14, 5)] {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let pick = base + (seed >> 32) as usize % n;
            self.strikes[pick] = self.clock;
        }
    }
    pub fn lamps(&self) -> [f32; 20] {
        let mut out = [0.; 20];
        let t = self.clock;
        for (k, slot) in out[..COUNT].iter_mut().enumerate() {
            let i = k as f64;
            let phase = 2.39 * i
                + (3.82 + t) * (1.19 + 0.31 * (2.4 * i).cos())
                + 0.54 * ((t * 0.38 + i).sin() - i.sin());
            let level = 0.49 + 0.31 * phase.cos() + 0.20 * (phase * 2.1 + i * 0.21).sin();
            let age = t - self.strikes[k];
            let strike = if age < 0.76 {
                1.94 * (1. - (-age * 37.).exp()) * (-age * 6.3).exp()
            } else {
                0.
            };
            *slot = (0.04 + level.powi(4) * 1.75 + strike).min(2.27) as f32;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_crystal_has_its_own_cycle_and_the_signal_is_bounded() {
        let mut a = Motion::default();
        let mut low = [f32::MAX; COUNT];
        let mut high = [0f32; COUNT];
        let mut prev = a.lamps();
        for _ in 0..1250 {
            a.step(0.032);
            let lamps = a.lamps();
            for k in 0..COUNT {
                let value = lamps[k];
                assert!(value.is_finite() && (value - prev[k]).abs() < 0.21);
                low[k] = low[k].min(value);
                high[k] = high[k].max(value);
            }
            assert_eq!(lamps[COUNT], 0.);
            prev = lamps;
        }
        for k in 0..COUNT {
            assert!(low[k] < 0.06 && high[k] > 1.);
        }
    }
    #[test]
    fn a_click_is_local_and_rejoins_the_independent_cycles() {
        let mut a = Motion::default();
        let mut rest = a.clone();
        a.pulse(1353);
        a.pulse(7700);
        a.step(0.065);
        rest.step(0.065);
        let lit = a.lamps();
        let base = rest.lamps();
        for group in [0..7, 7..14, 14..19] {
            assert_eq!(group.filter(|&k| lit[k] > base[k]).count(), 1);
        }
        for _ in 0..10 {
            a.step(0.1);
            rest.step(0.1);
        }
        assert_eq!(a.lamps(), rest.lamps());
        assert!(!a.responding());
    }
    #[test]
    fn oblique_camera_keeps_the_ray_in_the_positive_octant() {
        let mut a = Motion::default();
        for dx in [-90., 90.] {
            a.aim(dx, -dx, true);
            for _ in 0..20 {
                a.step(0.07);
            }
            assert!(!a.moving());
            assert!((21.0..=50.0).contains(&a.angle[0]));
            assert!((20.0..=35.0).contains(&a.angle[1]));
        }
    }
}
