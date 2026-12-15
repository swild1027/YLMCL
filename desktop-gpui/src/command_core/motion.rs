//! Three independent pulse trains. State sets a target activity level,
//! never a shared brightness oscillator. No polling or task per lamp.
const COUNT: usize = 19;
const REST: [f32; 2] = [35., 27.];
// Match the still used during loading, in reduced motion and after a
// compositor fault. Cross-fade the initial pulse instead of flashing.
const FIRST: [f64; COUNT] = [
    0.38, 1.38, 0.18, 0.58, 0.21, 0.37, 0.99, 1.17, 0.33, 0.73, 0.086, 0.25, 0.92, 0.47, 0.38,
    0.17, 1.07, 0.69, 0.38,
];

fn ease(x: f64) -> f64 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

#[derive(Clone, Copy, Default)]
struct Pulse {
    start: f64,
    rise: f64,
    fall: f64,
    strength: f64,
}
impl Pulse {
    fn at(self, now: f64) -> f64 {
        let age = now - self.start;
        if age <= 0. || age >= self.rise + self.fall {
            return 0.;
        }
        if age < self.rise {
            return self.strength * ease(age / self.rise);
        }
        let left = 1. - (age - self.rise) / self.fall;
        self.strength * left * left * (2. - left)
    }
}

// A deterministic stream per face keeps animation tests reproducible.
// User feedback uses a separate seed and never restarts the idle sequence.
#[derive(Clone, Copy)]
struct Stream(u64);
impl Stream {
    fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 32) as f64 / 4294967296.
    }
    fn index(&mut self, n: usize) -> usize {
        (self.unit() * n as f64) as usize
    }
}

#[derive(Clone)]
struct Face {
    first: usize,
    count: usize,
    random: Stream,
    next: f64,
    remaining: usize,
    previous: usize,
}
impl Face {
    fn new(first: usize, count: usize, next: f64) -> Self {
        Self {
            first,
            count,
            random: Stream((first as u64 + 1) * 75019),
            next,
            remaining: 0,
            previous: count,
        }
    }
    fn dispatch(&mut self, now: f64, activity: f64, ambient: &mut [Pulse; COUNT]) {
        // Each short run picks one to four scattered apertures, followed
        // by a longer pause. Stagger both the spacing and the fall times.
        let r = &mut self.random;
        while self.next <= now {
            let leader = self.remaining == 0;
            if leader {
                self.remaining = 1 + r.index(3) + usize::from(r.unit() < activity * 0.68);
            }
            let initial = r.index(self.count);
            let mut chosen = initial;
            let mut score = f64::NEG_INFINITY;
            for n in 0..self.count {
                let i = (initial + n) % self.count;
                if i == self.previous {
                    continue;
                }
                let existing = ambient[self.first + i];
                if existing.at(self.next) > 0.001 {
                    continue;
                }
                // Prefer rested crystals without cycling in index order.
                let rank = r.unit() + ((self.next - existing.start) / 8.).min(2.) * 0.54;
                if rank > score {
                    chosen = i;
                    score = rank;
                }
            }
            if score.is_finite() {
                let time = 1. - activity * 0.31;
                ambient[self.first + chosen] = Pulse {
                    start: self.next,
                    rise: time * (if leader { 0.56 } else { 0.48 } + 0.32 * r.unit()),
                    fall: time * (0.84 + 0.83 * r.unit()),
                    strength: (1.17 + 0.61 * r.unit() + if leader { 0.12 } else { 0. })
                        * (1. + 0.35 * activity),
                };
                self.previous = chosen;
            }
            self.remaining -= 1;
            let gap = if self.remaining == 0 {
                0.85 + 0.96 * r.unit()
            } else {
                0.125 + 0.21 * r.unit()
            };
            self.next += gap * (1. - 0.48 * activity);
        }
    }
}

#[derive(Clone)]
pub(super) struct Motion {
    clock: f64,
    pub angle: [f32; 2],
    target: [f32; 2],
    pub running: bool,
    activity: f64,
    faces: [Face; 3],
    ambient: [Pulse; COUNT],
    strikes: [Pulse; COUNT],
    last_strike: f64,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            clock: 0.,
            angle: REST,
            target: REST,
            running: false,
            activity: 0.,
            faces: [
                Face::new(0, 7, 0.11),
                Face::new(7, 7, 0.36),
                Face::new(14, 5, 0.65),
            ],
            ambient: [Pulse::default(); COUNT],
            strikes: [Pulse::default(); COUNT],
            last_strike: -8.,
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
            REST[0] + (dx * strength).clamp(-1., 1.) * 12.,
            REST[1] - (dy * strength).clamp(-1., 1.) * 6.,
        ];
    }
    pub fn moving(&self) -> bool {
        self.angle
            .into_iter()
            .zip(self.target)
            .any(|(a, b)| (a - b).abs() > 0.035)
    }
    pub fn responding(&self) -> bool {
        self.clock - self.last_strike < 0.97
    }
    pub fn step(&mut self, delta: f64) {
        let dt = delta.clamp(0., 0.19);
        self.clock += dt;
        let target = if self.running { 1. } else { 0. };
        self.activity += (target - self.activity) * (1. - (-dt * 1.42).exp());
        for face in &mut self.faces {
            face.dispatch(self.clock, self.activity, &mut self.ambient);
        }
        let mix = 1. - (-dt as f32 * 15.).exp();
        for (a, t) in self.angle.iter_mut().zip(self.target) {
            *a += mix * (t - *a);
            if (*a - t).abs() < 0.035 {
                *a = t;
            }
        }
    }

    pub fn pulse(&mut self, seed: u64) {
        if self.clock - self.last_strike < 0.18 {
            return;
        }
        self.last_strike = self.clock;
        let mut rng = Stream(seed ^ 0x05bb_3c65);
        for face in &self.faces {
            let local = rng.index(face.count);
            self.strikes[face.first + local] = Pulse {
                start: self.clock + 0.028 * rng.unit(),
                rise: 0.047 + 0.033 * rng.unit(),
                fall: 0.44 + 0.27 * rng.unit(),
                strength: 2.65 + 0.8 * rng.unit(),
            };
            if rng.unit() < 0.76 {
                let other = (local + 1 + rng.index(face.count - 1)) % face.count;
                self.strikes[face.first + other] = Pulse {
                    start: self.clock + 0.103 + 0.116 * rng.unit(),
                    rise: 0.065 + 0.046 * rng.unit(),
                    fall: 0.36 + 0.23 * rng.unit(),
                    strength: 1.38 + 0.7 * rng.unit(),
                };
            }
        }
    }
    pub fn lamps(&self) -> [f32; 20] {
        let mut out = [0.; 20];
        let t = self.clock;
        for (k, slot) in out[..COUNT].iter_mut().enumerate() {
            let i = k as f64;
            // The rest pose decays at different times. The little changes
            // behind unlit glass are independent of both event streams.
            let settle = ease(t / (0.91 + 0.15 * (k % 6) as f64));
            let pilot =
                0.032 + 0.018 * (t * (1.33 + 0.041 * i) + 2.93 * i).sin() + 0.078 * self.activity;
            let energy = pilot + self.ambient[k].at(t);
            *slot = (FIRST[k] + settle * (energy - FIRST[k]) + self.strikes[k].at(t)).clamp(0., 3.8)
                as f32;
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
    #[test]
    fn active_server_has_more_frequent_brighter_but_separate_events() {
        fn stats(running: bool) -> (usize, f32) {
            let mut m = Motion {
                running,
                ..Motion::default()
            };
            let mut rises = 0;
            let mut sum = 0.;
            let mut previous = m.lamps();
            let mut maximum = 0;
            for _ in 0..3750 {
                m.step(0.032);
                let levels = m.lamps();
                let lit = levels.iter().filter(|&&v| v > 0.7).count();
                maximum = maximum.max(lit);
                for k in 0..COUNT {
                    rises += usize::from(previous[k] < 0.7 && levels[k] >= 0.7);
                    sum += levels[k];
                }
                previous = levels;
            }
            println!(
                "running={running} rises={rises} average={} max_concurrent={maximum}",
                sum / (3750 * COUNT) as f32
            );
            assert!(maximum < COUNT);
            (rises, sum)
        }
        let quiet = stats(false);
        let busy = stats(true);
        assert!(busy.0 > quiet.0 * 3 / 2);
        assert!(busy.1 > quiet.1 * 1.5);
    }
}
