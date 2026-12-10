use std::future::{poll_fn, ready, Future};
use std::path::Path;
use std::task::Poll;
use tokio::{runtime::Builder, sync::oneshot};
use ylmcl_storage::{atomic::AtomicFile, checksum::ExpectedSha1, Integrity};

fn exercise(test: impl Future<Output = ()>) {
    Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap()
        .block_on(test);
}

async fn cancel_after_first_chunk(file: &mut AtomicFile) {
    let (start_tx, start_rx) = oneshot::channel();
    let (finish_tx, finish_rx) = std::sync::mpsc::channel();
    let blocker = tokio::task::spawn_blocking(move || {
        start_tx.send(()).unwrap();
        let _ = finish_rx.recv();
    });
    start_rx.await.unwrap();
    // Tokio 1.54's fs::File accepts chunks of up to 2 MiB. Its next write
    // cannot complete while the sole blocking worker is occupied.
    let large = vec![0x52; 4 * 1024 * 1024 + 1];
    tokio::select! {
        biased;
        outcome = file.write_all(&large) => panic!("not pending at the cancellation point: {outcome:?}"),
        () = ready(()) => {},
    }
    finish_tx.send(()).unwrap();
    blocker.await.unwrap();
}

async fn only_target(dir: &Path, name: &str) {
    let names = std::fs::read_dir(dir)
        .unwrap()
        .map(|x| x.unwrap().file_name())
        .collect::<Vec<_>>();
    assert_eq!(names, [name], "stray files after the operation");
}

#[test]
fn cancelling_creation_before_receiving_the_file_does_not_leave_a_temp() {
    exercise(async {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("previous");
        std::fs::write(&target, b"previous").unwrap();
        let mut create = Box::pin(AtomicFile::create(&target, Integrity::None));
        let mut temp = None;
        for _ in 0..3 {
            let (entered, running) = oneshot::channel();
            let (release, wait) = std::sync::mpsc::channel();
            let blocker = tokio::task::spawn_blocking(move || {
                entered.send(()).unwrap();
                let _ = wait.recv();
            });
            running.await.unwrap();
            // Queue the next filesystem operation without ever giving back
            // the newly created file to the caller of AtomicFile::create.
            let pending = poll_fn(|cx| Poll::Ready(create.as_mut().poll(cx).is_pending())).await;
            release.send(()).unwrap();
            blocker.await.unwrap();
            assert!(
                pending,
                "filesystem operation must be pending at this checkpoint"
            );
            tokio::task::spawn_blocking(|| ()).await.unwrap();
            temp = std::fs::read_dir(dir.path())
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| path != &target);
            if temp.is_some() {
                break;
            }
        }
        let temp = temp.expect("the blocking open must have created a temporary file");
        drop(create);
        assert!(
            !temp.exists(),
            "orphan temp after open was cancelled: {temp:?}"
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"previous");
        only_target(dir.path(), "previous").await;
    });
}

#[test]
fn unverified_write_cannot_publish() {
    exercise(async {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("new");
        let mut file = AtomicFile::create(&target, Integrity::None).await.unwrap();
        cancel_after_first_chunk(&mut file).await;
        assert!(file.commit().await.is_err());
        assert!(!target.exists());
    });
}

#[test]
fn sha1_without_size_cannot_publish_hidden_bytes() {
    exercise(async {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("new");
        let digest = ExpectedSha1::of_bytes(b"known");
        let mut file = AtomicFile::create(&target, Integrity::sha1(digest.hex(), None).unwrap())
            .await
            .unwrap();
        file.write_all(b"known").await.unwrap();
        cancel_after_first_chunk(&mut file).await;
        assert!(file.commit().await.is_err());
        assert!(!target.exists());
    });
}

#[test]
fn a_previous_target_is_preserved() {
    exercise(async {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("previous");
        std::fs::write(&target, b"previous").unwrap();
        let mut file = AtomicFile::create(&target, Integrity::None).await.unwrap();
        cancel_after_first_chunk(&mut file).await;
        let _ = file.commit().await;
        assert_eq!(std::fs::read(&target).unwrap(), b"previous");
        only_target(dir.path(), "previous").await;
    });
}

#[test]
fn abort_remains_available_and_removes_temporary_file() {
    exercise(async {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("previous");
        std::fs::write(&target, b"previous").unwrap();
        let mut file = AtomicFile::create(&target, Integrity::None).await.unwrap();
        cancel_after_first_chunk(&mut file).await;
        file.abort().await.unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"previous");
        only_target(dir.path(), "previous").await;
    });
}

#[test]
fn never_polled_write_does_not_poison() {
    exercise(async {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("new");
        let mut file = AtomicFile::create_with_sha1(&target, Integrity::None)
            .await
            .unwrap();
        drop(file.write_all(b"never executed"));
        file.write_all(b"good").await.unwrap();
        assert_eq!(
            file.commit_with_sha1().await.unwrap(),
            ExpectedSha1::of_bytes(b"good").hex()
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"good");
        only_target(dir.path(), "new").await;
    });
}

#[test]
fn a_later_write_cannot_resurrect_an_interrupted_file() {
    exercise(async {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("new");
        let mut file = AtomicFile::create_with_sha1(&target, Integrity::None)
            .await
            .unwrap();
        cancel_after_first_chunk(&mut file).await;
        let _ = file.write_all(b"later").await;
        assert!(file.commit_with_sha1().await.is_err());
        assert!(!target.exists());
        assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
    });
}
