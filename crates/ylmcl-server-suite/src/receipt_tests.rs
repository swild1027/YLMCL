use super::*;
fn request() -> Value {
    json!({"op":"maintain","id":"fixture","requestId":"aa-bb"})
}

#[test]
fn interrupted_worker() {
    let Some(dir) = std::env::var_os("YLMCL_SUITE_RECEIPT_FIXTURE") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    with_receipt(&dir, &request(), || {
        fs::write(dir.join("observed-effect"), b"once").unwrap();
        std::process::exit(73);
    })
    .unwrap();
}

#[test]
fn lost_reply_or_interrupted_side_effect_is_never_executed_twice() {
    let dir = tempfile::tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "service::receipt_tests::interrupted_worker"])
        .env("YLMCL_SUITE_RECEIPT_FIXTURE", dir.path())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(73));
    assert_eq!(
        fs::read(dir.path().join("observed-effect")).unwrap(),
        b"once"
    );
    let no_repeat = || -> Result<Value, String> { panic!("replayed an existing request") };
    assert!(with_receipt(dir.path(), &request(), no_repeat)
        .unwrap_err()
        .contains("中断"));
    let mut different = request();
    different["revision"] = json!(2);
    assert!(with_receipt(dir.path(), &different, no_repeat)
        .unwrap_err()
        .contains("其他请求"));
    let mut done = request();
    done["requestId"] = json!("cc-dd");
    drop(with_receipt(dir.path(), &done, || Ok(json!({"revision":3}))).unwrap());
    assert_eq!(
        with_receipt(dir.path(), &done, no_repeat).unwrap(),
        json!({"revision":3})
    );
}
