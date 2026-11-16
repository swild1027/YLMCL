// Included inside the real admission module to observe private state without
// changing the library or adding production instrumentation.
pub(crate) async fn review_queue(rounds: usize) {
    use std::future::Future;
    use std::sync::atomic::AtomicUsize;
    for waiting in [16, 64, 112, 256] {
        for global_full in [true, false] {
            let admission = Arc::new(Admission::new(if global_full { 16 } else { 128 }, 16));
            // Drive exactly one real sample() per round; no uncontrolled timer.
            admission.sampling.store(true, Ordering::Relaxed);
            let health = Arc::new(SourceHealth::new(Default::default()));
            let url = Url::parse("https://queue.test/file").unwrap();
            let mut held = Vec::new();
            for _ in 0..16 {
                held.push(
                    admission
                        .acquire(&url, &health, 0, RequestClass::Artifact)
                        .await
                        .unwrap(),
                );
            }
            let counts: Arc<Vec<AtomicUsize>> =
                Arc::new((0..waiting).map(|_| AtomicUsize::new(0)).collect());
            let finished = Arc::new(Notify::new());
            let mut jobs = tokio::task::JoinSet::new();
            for index in 0..waiting {
                let a = admission.clone();
                let h = health.clone();
                let u = url.clone();
                let c = counts.clone();
                let f = finished.clone();
                jobs.spawn(async move {
                    let mut acquire = Box::pin(a.acquire(
                        &u,
                        &h,
                        (index / 128 + 1) as u64,
                        RequestClass::Artifact,
                    ));
                    futures_util::future::poll_fn(|cx| {
                        let result = acquire.as_mut().poll(cx);
                        c[index].fetch_add(1, Ordering::Release);
                        f.notify_one();
                        result
                    })
                    .await
                });
            }
            tokio::time::timeout(Duration::from_secs(5), async {
                while counts.iter().any(|c| c.load(Ordering::Acquire) == 0) {
                    finished.notified().await;
                }
            })
            .await
            .unwrap();
            assert_eq!(admission.active.lock().unwrap().waiting.len(), waiting);
            let cpu_start = process_cpu_ns();
            let mut rows = Vec::new();
            for round in 0..rounds {
                let previous: Vec<_> = counts.iter().map(|c| c.load(Ordering::Acquire)).collect();
                let started = Instant::now();
                admission.sample(Instant::now());
                tokio::time::timeout(Duration::from_secs(5), async {
                    while counts
                        .iter()
                        .zip(&previous)
                        .any(|(c, p)| c.load(Ordering::Acquire) <= *p)
                    {
                        finished.notified().await;
                    }
                })
                .await
                .unwrap();
                let elapsed = started.elapsed().as_secs_f64() * 1000.0;
                let polls: usize = counts
                    .iter()
                    .zip(&previous)
                    .map(|(c, p)| c.load(Ordering::Acquire) - p)
                    .sum();
                assert_eq!(admission.active.lock().unwrap().waiting.len(), waiting);
                rows.push(
                    serde_json::json!({"round":round,"elapsed_ms":elapsed,"waiter_polls":polls}),
                );
            }
            let cpu_ms = cpu_start
                .zip(process_cpu_ns())
                .map(|(a, b)| (b - a) as f64 / 1_000_000.0);
            crate::emit(
                serde_json::json!({"suite":"queue","arm":if global_full {"global_full"} else {"origin_full_global_free"},
                "waiting":waiting,"held_requests":16,"global_ceiling":if global_full {16} else {128},
                "rounds":rounds,"process_cpu_ms":cpu_ms,"manual_production_sample_tick":true,"samples":rows}),
            );
            jobs.abort_all();
            while jobs.join_next().await.is_some() {}
            assert!(admission.active.lock().unwrap().waiting.is_empty());
            drop(held);
            assert_eq!(admission.available(), admission.ceiling());
        }
    }
}

#[cfg(windows)]
pub(crate) fn process_cpu_ns() -> Option<u128> {
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn GetProcessTimes(
            handle: *mut std::ffi::c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    let (mut c, mut e, mut k, mut u) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    if unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) } == 0 {
        return None;
    }
    let ticks = |v: FileTime| ((v.high as u64) << 32) | v.low as u64;
    Some((ticks(k) as u128 + ticks(u) as u128) * 100)
}

#[cfg(not(windows))]
pub(crate) fn process_cpu_ns() -> Option<u128> {
    None
}
