// Standalone research workload. No files, network, allocator tuning or YLMCL runtime.
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};

const MAX_WORKERS: usize = 4;
const EVENTS: usize = 1_000_003;
const WEIGHT: u64 = 4096;
const FLUSH_EVERY: usize = 64;

#[repr(align(64))]
struct Adjacent([AtomicU64; MAX_WORKERS]);

#[repr(align(64))]
struct Separate(AtomicU64);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Shared,
    Adjacent,
    Separate,
    Batched,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Adjacent => "adjacent",
            Self::Separate => "separate",
            Self::Batched => "batched",
        }
    }
}

fn run(mode: Mode, workers: usize) -> Duration {
    let adjacent = Adjacent(std::array::from_fn(|_| AtomicU64::new(0)));
    let separate: [Separate; MAX_WORKERS] = std::array::from_fn(|_| Separate(AtomicU64::new(0)));
    assert_eq!(std::mem::size_of::<Separate>(), 64);
    assert_eq!(adjacent.0.as_ptr() as usize % 64, 0);
    let ready = Barrier::new(workers + 1);
    let go = Barrier::new(workers + 1);
    let done = Barrier::new(workers + 1);

    let elapsed = thread::scope(|scope| {
        for worker in 0..workers {
            let counter = match mode {
                Mode::Shared | Mode::Batched => &adjacent.0[0],
                Mode::Adjacent => &adjacent.0[worker],
                Mode::Separate => &separate[worker].0,
            };
            let (ready, go, done) = (&ready, &go, &done);
            scope.spawn(move || {
                ready.wait();
                go.wait();
                if mode == Mode::Batched {
                    let mut pending = 0;
                    for index in 1..=EVENTS {
                        pending += black_box(WEIGHT);
                        if index % FLUSH_EVERY == 0 {
                            counter.fetch_add(pending, Relaxed);
                            pending = 0;
                        }
                    }
                    if pending != 0 {
                        counter.fetch_add(pending, Relaxed);
                    }
                } else {
                    for _ in 0..EVENTS {
                        counter.fetch_add(black_box(WEIGHT), Relaxed);
                    }
                }
                done.wait();
            });
        }
        ready.wait();
        let start = Instant::now();
        go.wait();
        done.wait();
        start.elapsed()
    });
    let total: u64 = adjacent.0.iter().map(|c| c.load(Relaxed)).sum::<u64>()
        + separate.iter().map(|c| c.0.load(Relaxed)).sum::<u64>();
    assert_eq!(total, workers as u64 * EVENTS as u64 * WEIGHT);
    elapsed
}

fn main() {
    use Mode::*;
    let orders = [
        [Shared, Adjacent, Batched, Separate],
        [Adjacent, Separate, Shared, Batched],
        [Separate, Batched, Adjacent, Shared],
        [Batched, Shared, Separate, Adjacent],
    ];
    println!("workers,round,mode,ms");
    for workers in [1, MAX_WORKERS] {
        for mode in orders[0] {
            run(mode, workers);
        }
        for round in 0..8 {
            for mode in orders[round % orders.len()] {
                let ms = run(mode, workers).as_secs_f64() * 1000.0;
                println!("{workers},{},{},{ms:.3}", round + 1, mode.name());
            }
        }
    }
}
