//! Microsoft account integration tests against a local HTTP fixture.
//!
//! These prove the polling, terminal-state and credential rules without any
//! real Microsoft/Xbox/Minecraft call: every endpoint the flow touches is
//! served locally, and the numbers here are test facts, not production claims.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use ylmcl_app::{AppConfig, AppService, AuthSettings};
use ylmcl_contract::{AuthAttemptSnapshot, AuthAttemptTargetRequest, AuthState};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    PendingThenSuccess,
    SlowDownThenSuccess,
    Reject,
    Expired,
    XboxRestricted,
    NoEntitlement,
    NoProfile,
    RateLimited,
    Timeout,
    OversizedDeviceCode,
}

#[derive(Debug)]
struct MockState {
    mode: Mode,
    token_calls: usize,
    refresh_calls: usize,
    mc_expires_in: u64,
    refresh_invalid_grant: bool,
    refresh_delay_ms: u64,
}

struct Mock {
    base: String,
    state: Arc<Mutex<MockState>>,
}

async fn start_mock(mode: Mode, mc_expires_in: u64) -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let state = Arc::new(Mutex::new(MockState {
        mode,
        token_calls: 0,
        refresh_calls: 0,
        mc_expires_in,
        refresh_invalid_grant: false,
        refresh_delay_ms: 0,
    }));
    let shared = Arc::clone(&state);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let state = Arc::clone(&shared);
            tokio::spawn(async move {
                let _ = handle(stream, state).await;
            });
        }
    });
    Mock {
        base: format!("http://{addr}"),
        state,
    }
}

async fn handle(mut stream: TcpStream, state: Arc<Mutex<MockState>>) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(end) = find_head_end(&buffer) {
            let head = String::from_utf8_lossy(&buffer[..end]).to_string();
            let length = header_value(&head, "content-length")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0);
            while buffer.len() < end + 4 + length {
                let read = stream.read(&mut chunk).await?;
                if read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
            }
            let body = String::from_utf8_lossy(&buffer[end + 4..]).to_string();
            let path = head
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/")
                .to_string();
            let delay = {
                let state = state.lock().unwrap();
                if path == "/token" && body.contains("grant_type=refresh_token") {
                    state.refresh_delay_ms
                } else if path == "/token" && state.mode == Mode::Timeout {
                    200
                } else {
                    0
                }
            };
            if delay > 0 {
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            let (status, payload) = route(&path, &body, &state);
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            );
            stream.write_all(response.as_bytes()).await?;
            return Ok(());
        }
    }
    Ok(())
}

fn route(path: &str, body: &str, state: &Arc<Mutex<MockState>>) -> (u16, String) {
    match path {
        "/devicecode" => {
            if state.lock().unwrap().mode == Mode::OversizedDeviceCode {
                return (
                    200,
                    format!("{{\"padding\":\"{}\"}}", "x".repeat(256 * 1024)),
                );
            }
            (
                200,
                r#"{"user_code":"ABCD-EFGH","device_code":"DEVICE","verification_uri":"https://microsoft.com/devicelogin","interval":1,"expires_in":900}"#.to_string(),
            )
        }
        "/token" => {
            let mut state = state.lock().unwrap();
            if body.contains("grant_type=refresh_token") {
                state.refresh_calls += 1;
                state.mc_expires_in = 86_400;
                if state.refresh_invalid_grant {
                    return (
                        400,
                        r#"{"error":"invalid_grant","error_description":"revoked"}"#.to_string(),
                    );
                }
                return (
                    200,
                    r#"{"access_token":"ms-refreshed","refresh_token":"ROTATED"}"#.to_string(),
                );
            }
            state.token_calls += 1;
            match state.mode {
                Mode::Reject => (
                    400,
                    r#"{"error":"access_denied","error_description":"declined"}"#.to_string(),
                ),
                Mode::Expired => (400, r#"{"error":"expired_token"}"#.to_string()),
                Mode::RateLimited => (429, r#"{"error":"temporarily_unavailable"}"#.to_string()),
                Mode::PendingThenSuccess if state.token_calls == 1 => {
                    (400, r#"{"error":"authorization_pending"}"#.to_string())
                }
                Mode::SlowDownThenSuccess if state.token_calls == 1 => {
                    (400, r#"{"error":"slow_down"}"#.to_string())
                }
                _ => (
                    200,
                    r#"{"access_token":"ms-token","refresh_token":"REFRESH-1"}"#.to_string(),
                ),
            }
        }
        "/xbl" => (
            200,
            r#"{"Token":"XBL-TOKEN","DisplayClaims":{"xui":[{"uhs":"UHS-1"}]}}"#.to_string(),
        ),
        "/xsts" => {
            if state.lock().unwrap().mode == Mode::XboxRestricted {
                (401, r#"{"XErr":2148916233}"#.to_string())
            } else {
                (
                    200,
                    r#"{"Token":"XSTS-TOKEN","DisplayClaims":{"xui":[{"xid":"999","uhs":"UHS-1"}]}}"#.to_string(),
                )
            }
        }
        "/mc" => {
            let expires = state.lock().unwrap().mc_expires_in;
            (
                200,
                format!(r#"{{"access_token":"MC-TOKEN","expires_in":{expires}}}"#),
            )
        }
        "/entitlements" => {
            if state.lock().unwrap().mode == Mode::NoEntitlement {
                (200, r#"{"items":[]}"#.to_string())
            } else {
                (
                    200,
                    r#"{"items":[{"name":"product_minecraft"}]}"#.to_string(),
                )
            }
        }
        "/profile" => {
            if state.lock().unwrap().mode == Mode::NoProfile {
                (404, r#"{"error":"not_found"}"#.to_string())
            } else {
                (
                    200,
                    r#"{"id":"069a79f4-44e9-4726-a5be-fca90e38aaf5","name":"TestPlayer"}"#
                        .to_string(),
                )
            }
        }
        _ => (404, r#"{"error":"not_found"}"#.to_string()),
    }
}

fn find_head_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

fn header_value(head: &str, name: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key.eq_ignore_ascii_case(name) {
            Some(value.trim().to_string())
        } else {
            None
        }
    })
}

fn auth_settings(server: &Mock) -> AuthSettings {
    AuthSettings {
        device_code_url: format!("{}/devicecode", server.base),
        token_url: format!("{}/token", server.base),
        xbl_url: format!("{}/xbl", server.base),
        xsts_url: format!("{}/xsts", server.base),
        mc_login_url: format!("{}/mc", server.base),
        mc_entitlements_url: format!("{}/entitlements", server.base),
        mc_profile_url: format!("{}/profile", server.base),
        client_id: Some("test-client".to_string()),
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-tmp")
        .join("auth-flow");
    std::fs::create_dir_all(&base).expect("test temp base");
    let dir = base.join(format!("{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("test temp dir");
    dir
}

fn config(dir: &Path, server: &Mock) -> AppConfig {
    AppConfig {
        data_dir: Some(dir.to_path_buf()),
        http_timeout: Duration::from_secs(5),
        auth: auth_settings(server),
        ..AppConfig::default()
    }
}

async fn wait_terminal(service: &AppService, attempt_id: &str) -> AuthAttemptSnapshot {
    for _ in 0..100 {
        let snapshot = service
            .auth_status(&AuthAttemptTargetRequest {
                attempt_id: attempt_id.to_string(),
            })
            .expect("known attempt");
        if snapshot.state.is_terminal() {
            return snapshot;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the authorization attempt never reached a terminal state");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_device_code_chain_adds_one_account_and_a_protected_credential() {
    let dir = temp_dir("success");
    let server = start_mock(Mode::PendingThenSuccess, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    assert_eq!(started.state, AuthState::WaitingForUser);
    assert_eq!(started.user_code, "ABCD-EFGH");
    assert!(!started.verification_uri.is_empty());

    let finished = wait_terminal(&service, &started.attempt_id).await;
    assert_eq!(finished.state, AuthState::Succeeded, "{finished:?}");
    let account = finished.account.expect("summary");
    assert_eq!(account.player_name, "TestPlayer");
    assert_eq!(account.player_uuid, "069a79f4-44e9-4726-a5be-fca90e38aaf5");

    let accounts = service.accounts().expect("accounts");
    assert_eq!(accounts.accounts.len(), 1);
    assert!(accounts.selected_account_id.is_none());

    let credential = dir
        .join("auth")
        .join("credentials")
        .join("msa-069a79f444e94726a5befca90e38aaf5.json");
    let raw = std::fs::read_to_string(&credential).expect("credential file");
    assert!(raw.contains("dpapi:"), "{raw}");
    assert!(
        !raw.contains("REFRESH-1"),
        "the refresh token is not plaintext"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rejected_authorization_reports_auth_rejected_and_adds_no_account() {
    let dir = temp_dir("reject");
    let server = start_mock(Mode::Reject, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    assert_eq!(finished.state, AuthState::Rejected, "{finished:?}");
    let error = finished.error.expect("error");
    assert_eq!(error.code, ylmcl_contract::ErrorCode::AuthRejected);
    assert!(service.accounts().expect("accounts").accounts.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_expired_device_code_reports_auth_expired() {
    let dir = temp_dir("expired");
    let server = start_mock(Mode::Expired, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    assert_eq!(finished.state, AuthState::Expired, "{finished:?}");
    assert_eq!(
        finished.error.expect("error").code,
        ylmcl_contract::ErrorCode::AuthExpired
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancelled_attempt_never_adds_its_late_account() {
    let dir = temp_dir("cancel");
    let server = start_mock(Mode::PendingThenSuccess, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let cancelled = service
        .cancel_auth(&AuthAttemptTargetRequest {
            attempt_id: started.attempt_id.clone(),
        })
        .expect("cancel");
    assert_eq!(cancelled.state, AuthState::Cancelled);
    // The polling task wakes after one interval; its late success must not
    // resurrect the account.
    tokio::time::sleep(Duration::from_millis(1_800)).await;
    assert!(service.accounts().expect("accounts").accounts.is_empty());
    let snapshot = service
        .auth_status(&AuthAttemptTargetRequest {
            attempt_id: started.attempt_id.clone(),
        })
        .expect("status");
    assert_eq!(snapshot.state, AuthState::Cancelled);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_credential_store_failure_keeps_the_account_out_of_the_index() {
    let dir = temp_dir("store-failure");
    let server = start_mock(Mode::PendingThenSuccess, 86_400).await;
    // Make the credential path a directory: writing the file must fail.
    let blocker = dir
        .join("auth")
        .join("credentials")
        .join("msa-069a79f444e94726a5befca90e38aaf5.json");
    std::fs::create_dir_all(&blocker).expect("blocker");
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    assert_eq!(finished.state, AuthState::Failed, "{finished:?}");
    assert_eq!(
        finished.error.expect("error").code,
        ylmcl_contract::ErrorCode::CredentialStorageFailed
    );
    assert!(service.accounts().expect("accounts").accounts.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unknown_account_id_is_never_silently_offline() {
    let dir = temp_dir("unknown-account");
    let server = start_mock(Mode::PendingThenSuccess, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let mut request = ylmcl_contract::LaunchRequest::new("1.20.1", dir.join("game"));
    request.account_id = Some("msa-does-not-exist".to_string());
    let error = service.launch(request).await.expect_err("unknown account");
    assert_eq!(error.code, ylmcl_contract::ErrorCode::InvalidArgument);
    assert!(
        error.message.contains("no stored account"),
        "{}",
        error.message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_concurrent_launches_share_one_refresh() {
    let dir = temp_dir("single-flight");
    let server = start_mock(Mode::PendingThenSuccess, 1).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    assert_eq!(finished.state, AuthState::Succeeded, "{finished:?}");
    let account_id = finished.account.expect("summary").account_id;
    // Different scopes: one instance cannot be launched twice at the same time,
    // but two instances may share the account and its refresh.
    let mut first = ylmcl_contract::LaunchRequest::new("1.20.1", dir.join("game-a"));
    first.account_id = Some(account_id.clone());
    let mut second = ylmcl_contract::LaunchRequest::new("1.20.1", dir.join("game-b"));
    second.account_id = Some(account_id);
    let (first, second) = tokio::join!(service.launch(first), service.launch(second));
    let first = first.expect_err("the version is not installed");
    let second = second.expect_err("the version is not installed");
    assert!(
        first.message.contains("is not installed"),
        "{}",
        first.message
    );
    assert!(
        second.message.contains("is not installed"),
        "{}",
        second.message
    );
    assert_eq!(
        server.state.lock().unwrap().refresh_calls,
        1,
        "concurrent launches must share a single refresh"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_invalid_grant_marks_the_account_for_reauthorization() {
    let dir = temp_dir("reauth-refresh");
    let server = start_mock(Mode::PendingThenSuccess, 1).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    let account_id = finished.account.expect("summary").account_id;
    server.state.lock().unwrap().refresh_invalid_grant = true;
    let mut request = ylmcl_contract::LaunchRequest::new("1.20.1", dir.join("game"));
    request.account_id = Some(account_id);
    let error = service.launch(request).await.expect_err("refresh rejected");
    assert_eq!(error.code, ylmcl_contract::ErrorCode::NeedsReauth);
    let accounts = service.accounts().expect("accounts");
    assert!(
        accounts.accounts[0].needs_reauth,
        "the account is now signed out"
    );
    let mut again = ylmcl_contract::LaunchRequest::new("1.20.1", dir.join("game"));
    again.account_id = Some(accounts.accounts[0].account_id.clone());
    let error = service
        .launch(again)
        .await
        .expect_err("needs reauthorization");
    assert_eq!(error.code, ylmcl_contract::ErrorCode::NeedsReauth);
    assert!(
        error.message.contains("authorized again"),
        "{}",
        error.message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_selected_account_does_not_change_the_legacy_offline_default() {
    let dir = temp_dir("selection");
    let server = start_mock(Mode::PendingThenSuccess, 1).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    let account_id = finished.account.expect("summary").account_id;
    service
        .select_account(&ylmcl_contract::AccountTargetRequest {
            account_id: account_id.clone(),
        })
        .expect("select");
    let request = ylmcl_contract::LaunchRequest::new("1.20.1", dir.join("game"));
    let error = service.launch(request).await.expect_err("not installed");
    assert!(
        error.message.contains("is not installed"),
        "the legacy offline launch failed on the missing version: {}",
        error.message
    );
    assert_eq!(
        server.state.lock().unwrap().refresh_calls,
        0,
        "a selected UI account must not change an unnamed legacy launch"
    );
    let cleared = service.clear_account_selection().expect("clear selection");
    assert_eq!(cleared.accounts.len(), 1);
    assert!(cleared.selected_account_id.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_removed_account_never_gets_its_credential_back() {
    let dir = temp_dir("remove-during-refresh");
    let server = start_mock(Mode::PendingThenSuccess, 1).await;
    let service = Arc::new(AppService::new(config(&dir, &server)).expect("service"));
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    let account_id = finished.account.expect("summary").account_id;
    server.state.lock().unwrap().refresh_delay_ms = 800;
    let credential = dir
        .join("auth")
        .join("credentials")
        .join(format!("{account_id}.json"));
    assert!(
        credential.is_file(),
        "the login session wrote the credential"
    );
    let mut request = ylmcl_contract::LaunchRequest::new("1.20.1", dir.join("game"));
    request.account_id = Some(account_id.clone());
    let launching = Arc::clone(&service);
    let launch = tokio::spawn(async move { launching.launch(request).await });
    tokio::time::sleep(Duration::from_millis(250)).await;
    let other = AppService::new(config(&dir, &server)).expect("second entry point");
    other
        .remove_account(&ylmcl_contract::AccountTargetRequest {
            account_id: account_id.clone(),
        })
        .expect("remove from another entry point");
    let error = launch
        .await
        .expect("joined")
        .expect_err("the removed account cannot launch");
    assert_eq!(error.code, ylmcl_contract::ErrorCode::InvalidArgument);
    assert!(
        error.message.contains("late result was discarded"),
        "{}",
        error.message
    );
    assert!(service.accounts().expect("accounts").accounts.is_empty());
    assert!(
        !credential.is_file(),
        "the in-flight refresh must not recreate the removed credential"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_index_write_failure_leaves_no_credential_behind() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = temp_dir("index-failure");
    let server = start_mock(Mode::PendingThenSuccess, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    service.accounts().expect("initial readable empty index");
    let index = dir.join("auth").join("accounts.json");
    std::fs::write(
        &index,
        br#"{"schema_version":1,"accounts":[],"generation":0}"#,
    )
    .expect("readable index");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(1)
        .open(&index)
        .expect("hold the readable index without delete sharing");
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    assert_eq!(finished.state, AuthState::Failed, "{finished:?}");
    let credential = dir
        .join("auth")
        .join("credentials")
        .join("msa-069a79f444e94726a5befca90e38aaf5.json");
    assert!(
        !credential.is_file(),
        "the orphan credential must be removed"
    );
    drop(held);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reopened_service_reconciles_missing_and_orphan_credentials() {
    let dir = temp_dir("reconcile-reopen");
    let server = start_mock(Mode::PendingThenSuccess, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    assert_eq!(finished.state, AuthState::Succeeded, "{finished:?}");
    let account_id = finished.account.expect("summary").account_id;
    let credentials = dir.join("auth").join("credentials");
    let credential = credentials.join(format!("{account_id}.json"));
    assert!(credential.is_file());
    std::fs::remove_file(&credential).expect("drop the credential");
    let orphan = credentials.join("msa-orphan.json");
    std::fs::write(&orphan, b"{}").expect("write an orphan");

    let reopened = AppService::new(config(&dir, &server)).expect("reopened service");
    let listed = reopened.accounts().expect("accounts after reopen");
    let missing = listed
        .accounts
        .iter()
        .find(|account| account.account_id == account_id)
        .expect("the indexed account stays visible");
    assert!(
        missing.needs_reauth,
        "an account without a credential must ask for authorization again"
    );
    assert!(!orphan.exists(), "the orphan credential must be removed");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slow_down_backs_off_the_backend_device_poll() {
    let dir = temp_dir("slow-down");
    let server = start_mock(Mode::SlowDownThenSuccess, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let began = std::time::Instant::now();
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    assert_eq!(finished.state, AuthState::Succeeded, "{finished:?}");
    assert_eq!(server.state.lock().unwrap().token_calls, 2);
    assert!(
        began.elapsed() >= Duration::from_secs(6),
        "the backend did not honor slow_down: {:?}",
        began.elapsed()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn xbox_entitlement_and_profile_failures_have_stable_error_codes() {
    for (mode, code) in [
        (
            Mode::XboxRestricted,
            ylmcl_contract::ErrorCode::XboxRestricted,
        ),
        (
            Mode::NoEntitlement,
            ylmcl_contract::ErrorCode::NoEntitlement,
        ),
        (Mode::NoProfile, ylmcl_contract::ErrorCode::NoEntitlement),
    ] {
        let dir = temp_dir("service-failure");
        let server = start_mock(mode, 86_400).await;
        let service = AppService::new(config(&dir, &server)).expect("service");
        let started = service.start_auth(Default::default()).await.expect("start");
        let finished = wait_terminal(&service, &started.attempt_id).await;
        assert_eq!(finished.state, AuthState::Failed, "{mode:?}: {finished:?}");
        assert_eq!(finished.error.expect("error").code, code, "{mode:?}");
        assert!(service.accounts().expect("accounts").accounts.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rate_limiting_stops_instead_of_polluting_the_service_with_retries() {
    let dir = temp_dir("rate-limit");
    let server = start_mock(Mode::RateLimited, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    assert_eq!(finished.state, AuthState::Failed, "{finished:?}");
    assert_eq!(
        finished.error.expect("error").code,
        ylmcl_contract::ErrorCode::NetworkFailed
    );
    assert_eq!(server.state.lock().unwrap().token_calls, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_authentication_timeout_is_a_network_failure_not_a_new_account() {
    let dir = temp_dir("timeout");
    let server = start_mock(Mode::Timeout, 86_400).await;
    let mut configuration = config(&dir, &server);
    configuration.http_timeout = Duration::from_millis(50);
    let service = AppService::new(configuration).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let finished = wait_terminal(&service, &started.attempt_id).await;
    assert_eq!(finished.state, AuthState::Failed, "{finished:?}");
    assert_eq!(
        finished.error.expect("error").code,
        ylmcl_contract::ErrorCode::NetworkFailed
    );
    assert!(service.accounts().expect("accounts").accounts.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_oversized_authentication_response_is_rejected_before_json_parsing() {
    let dir = temp_dir("oversized");
    let server = start_mock(Mode::OversizedDeviceCode, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let error = service.start_auth(Default::default()).await.unwrap_err();
    assert_eq!(error.code, ylmcl_contract::ErrorCode::NetworkFailed);
    assert!(error.message.contains("byte limit"), "{}", error.message);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_corrupt_credential_never_becomes_an_offline_launch() {
    let dir = temp_dir("corrupt-credential");
    let server = start_mock(Mode::PendingThenSuccess, 1).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let account_id = wait_terminal(&service, &started.attempt_id)
        .await
        .account
        .expect("account")
        .account_id;
    let credential = dir
        .join("auth")
        .join("credentials")
        .join(format!("{account_id}.json"));
    std::fs::write(&credential, b"not a protected credential").expect("corrupt");
    let mut request = ylmcl_contract::LaunchRequest::new("1.20.1", dir.join("game"));
    request.account_id = Some(account_id);
    let error = service
        .launch(request)
        .await
        .expect_err("corrupt credential");
    assert_eq!(
        error.code,
        ylmcl_contract::ErrorCode::CredentialStorageFailed
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_credential_delete_can_be_retried_without_resurrecting_the_account() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = temp_dir("delete-retry");
    let server = start_mock(Mode::PendingThenSuccess, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    let account_id = wait_terminal(&service, &started.attempt_id)
        .await
        .account
        .expect("account")
        .account_id;
    let credential = dir
        .join("auth")
        .join("credentials")
        .join(format!("{account_id}.json"));
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(1)
        .open(&credential)
        .expect("hold the credential without delete sharing");
    let error = service
        .remove_account(&ylmcl_contract::AccountTargetRequest {
            account_id: account_id.clone(),
        })
        .expect_err("Windows must reject deletion while the file is held");
    assert_eq!(
        error.code,
        ylmcl_contract::ErrorCode::CredentialStorageFailed
    );
    assert!(service.accounts().expect("accounts").accounts.is_empty());
    drop(held);
    let remaining = service
        .remove_account(&ylmcl_contract::AccountTargetRequest { account_id })
        .expect("retry removes only the orphaned credential");
    assert!(remaining.accounts.is_empty());
    assert!(!credential.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_cancels_authorization_and_a_late_response_adds_nothing() {
    let dir = temp_dir("shutdown");
    let server = start_mock(Mode::PendingThenSuccess, 86_400).await;
    let service = AppService::new(config(&dir, &server)).expect("service");
    let started = service.start_auth(Default::default()).await.expect("start");
    service.shutdown().await;
    let cancelled = service
        .auth_status(&AuthAttemptTargetRequest {
            attempt_id: started.attempt_id,
        })
        .expect("cancelled status");
    assert_eq!(cancelled.state, AuthState::Cancelled);
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    assert!(service.accounts().expect("accounts").accounts.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_late_device_code_cannot_replace_a_newer_login_or_survive_shutdown() {
    for shutdown in [false, true] {
        let data = tempfile::tempdir().unwrap();
        let server = start_mock(Mode::PendingThenSuccess, 86_400).await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut cfg = config(data.path(), &server);
        cfg.auth.device_code_url = format!("http://{}/device", listener.local_addr().unwrap());
        let service = AppService::new(cfg).unwrap();
        let first = service.clone();
        let early = tokio::spawn(async move { first.start_auth(Default::default()).await });
        let receive = || async {
            let (mut stream, _) = tokio::time::timeout(Duration::from_secs(4), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let mut bytes = Vec::new();
            let mut one = [0; 1024];
            loop {
                let n = stream.read(&mut one).await.unwrap();
                assert_ne!(n, 0);
                bytes.extend_from_slice(&one[..n]);
                if let Some(end) = find_head_end(&bytes) {
                    let h = String::from_utf8_lossy(&bytes[..end]);
                    let len: usize = header_value(&h, "content-length").unwrap().parse().unwrap();
                    if bytes.len() >= end + 4 + len {
                        return stream;
                    }
                }
            }
        };
        let reply = |mut stream: TcpStream| async move {
            let payload =
                r#"{"user_code":"TEST","device_code":"test","expires_in":900,"interval":60}"#;
            let bytes=format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",payload.len());
            let _ = stream.write_all(bytes.as_bytes()).await;
        };
        let delayed = receive().await;
        let current = if shutdown {
            service.shutdown().await;
            None
        } else {
            let next = service.clone();
            let second = tokio::spawn(async move { next.start_auth(Default::default()).await });
            reply(receive().await).await;
            Some(second.await.unwrap().unwrap())
        };
        reply(delayed).await;
        let observed = early.await.unwrap();
        assert!(
            matches!(observed,Err(ref e) if e.code==ylmcl_contract::ErrorCode::Cancelled)
                || matches!(observed,Ok(ref r) if r.state==AuthState::Cancelled)
        );
        if let Some(snapshot) = current {
            let req = AuthAttemptTargetRequest {
                attempt_id: snapshot.attempt_id,
            };
            assert_eq!(
                service.auth_status(&req).unwrap().state,
                AuthState::WaitingForUser
            );
            assert_eq!(
                service.cancel_auth(&req).unwrap().state,
                AuthState::Cancelled
            );
        }
        assert!(service.accounts().unwrap().accounts.is_empty());
    }
}
