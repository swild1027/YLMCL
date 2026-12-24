use crate::{Desktop, Page, file_work::FileWork};
use gpui_kit::{
    AppContext as _, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use std::{
    io::{Read as _, Write as _},
    net::TcpListener,
    sync::Arc,
    time::{Duration, Instant},
};
use ylmcl_app::{AppConfig, AppService, AuthSettings};

fn local_authorization() -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let worker = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(20);
        for (status, body) in [
            (
                "503 Service Unavailable",
                r#"{"error":"qa-temporarily-unavailable"}"#,
            ),
            (
                "200 OK",
                // The local server simulates the response, never the browser target.
                r#"{"user_code":"TEST-ONLY","device_code":"isolated-test","verification_uri":"https://microsoft.com/devicelogin","interval":30,"expires_in":180}"#,
            ),
        ] {
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(
                            Instant::now() < deadline,
                            "no request to local auth fixture"
                        );
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => panic!("failed to accept local test request: {e}"),
                }
            };
            // Windows can inherit the listener's nonblocking mode in accept.
            // Only the accept loop polls; reads/writes use socket deadlines.
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut received = Vec::new();
            let mut buffer = [0; 1024];
            loop {
                let n = stream.read(&mut buffer).unwrap();
                assert!(n != 0 && received.len() < 4096);
                received.extend_from_slice(&buffer[..n]);
                let Some(end) = received.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                let headers = std::str::from_utf8(&received[..end]).unwrap();
                assert!(headers.starts_with("POST /devicecode "));
                let length: usize = headers
                    .lines()
                    .find_map(|line| {
                        let (k, v) = line.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse().unwrap())
                    })
                    .unwrap();
                if received.len() >= end + 4 + length {
                    break;
                }
            }
            write!(stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ).unwrap();
        }
    });
    (base, worker)
}

#[gpui_kit::test]
async fn authorization_can_fail_then_cancel_without_switching_the_saved_identity(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("profile");
    let (auth_base, fixture) = local_authorization();
    let service = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            auth: AuthSettings {
                client_id: Some("synthetic-local-client".into()),
                device_code_url: format!("{auth_base}/devicecode"),
                token_url: format!("{auth_base}/token"),
                ..AuthSettings::default()
            },
            ..Default::default()
        })
        .unwrap(),
    );
    service.create_offline_account("RiverA").unwrap();
    let saved = service.create_offline_account("RiverB").unwrap();
    assert!(saved.selected_account_id.is_some());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let handle = rt.handle().clone();
    let (settings, preferences) = crate::preferences::Panel::load(data.clone(), handle.clone());
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        crate::session_window::init(cx);
        cx.set_global(preferences);
        cx.set_reduce_motion(true);
        crate::view::install_theme(Page::Player, cx);
    });
    let window = cx.open_window(size(px(1200.), px(900.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let files = FileWork::Headless(cx.background_executor().clone());
        let desktop =
            cx.new(|cx| Desktop::new(data, service.clone(), handle, settings, files, w, cx));
        Root::new(desktop, w, cx)
    });
    let wait = Duration::from_secs(10);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("account-link").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("account-link", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| w.try_find("add-ms").is_some())
        .await;
    cx.update_window(window.into(), |_, w, cx| w.click("add-ms", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("retry-ms-start").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("retry-ms-start", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("cancel-device").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("cancel-device", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("cancel-device").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("accounts-back", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| w.try_find("add-ms").is_some())
        .await;
    cx.update_window(window.into(), |_, w, cx| w.click("accounts-back", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("accounts-back").is_none()
    })
    .await;
    assert_eq!(
        service.accounts().unwrap().selected_account_id,
        saved.selected_account_id
    );
    assert_eq!(
        service.accounts().unwrap().accounts.len(),
        saved.accounts.len()
    );
    fixture.join().unwrap();
}
