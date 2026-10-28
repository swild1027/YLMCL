use std::process::Command;

/// A panic is still one terminal line, not zero and not a second one after a
/// failure. The hidden environment variable trips the hook before any network
/// or file work.
#[test]
fn a_panic_writes_exactly_one_terminal_line() {
    let output = Command::new(env!("CARGO_BIN_EXE_ylmcl-cli"))
        .args(["install", "--json"])
        .env("YLMCL_TEST_PANIC", "1")
        .output()
        .expect("run the cli");
    assert!(!output.status.success(), "the injected panic must fail");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let terminal: Vec<&str> = stdout
        .lines()
        .filter(|line| line.contains("\"event\":\"failed\""))
        .collect();
    assert_eq!(
        terminal.len(),
        1,
        "expected exactly one terminal line, got: {stdout}"
    );
    let value: serde_json::Value =
        serde_json::from_str(terminal[0]).expect("the terminal line is json");
    let message = value["message"].as_str().expect("message string");
    assert!(message.contains("internal error"), "message: {message}");
}
