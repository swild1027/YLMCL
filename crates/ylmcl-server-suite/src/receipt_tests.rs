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

#[test]
fn history_append_failure_preserves_the_original_reply_and_replay() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("history.jsonl")).unwrap();
    let ok = request();
    let failed = json!({"op":"start","id":"fixture","requestId":"bb-aa"});
    let expected = json!({"generation":"123","pid":42,"state":"starting"});

    assert_eq!(
        with_receipt(dir.path(), &ok, || Ok(expected.clone())).unwrap(),
        expected
    );
    assert_eq!(
        with_receipt(dir.path(), &failed, || Err("没有启动".into())).unwrap_err(),
        "没有启动"
    );
    let forbidden = || panic!("a completed receipt must never rerun the action");
    assert_eq!(with_receipt(dir.path(), &ok, forbidden).unwrap(), expected);
    assert_eq!(
        with_receipt(dir.path(), &failed, forbidden).unwrap_err(),
        "没有启动"
    );
}

#[cfg(windows)]
#[test]
fn a_terminal_receipt_write_error_remains_unconfirmed_and_is_not_replayed() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let pending = dir.path().join("requests/aa-bb.json");
    let mut locked = None;
    let result = with_receipt(dir.path(), &request(), || {
        // The pending intent exists at this point. Deny replacing it with
        // the terminal result while leaving that original intent intact.
        locked = Some(
            fs::File::options()
                .read(true)
                .share_mode(3)
                .open(&pending)
                .unwrap(),
        );
        Ok(json!({"state":"starting","pid":42}))
    });
    drop(locked);

    assert!(result.unwrap_err().contains("核对实际状态"));
    assert!(read_optional(&pending).unwrap()["value"].is_null());
    let replay = with_receipt(dir.path(), &request(), || {
        panic!("uncertain action was repeated")
    });
    assert!(replay.unwrap_err().contains("中断"));
}
