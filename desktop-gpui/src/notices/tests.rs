use super::{
    feed,
    store::{self, AnnouncementMode, Settings},
};
use serde_json::json;
use ylmcl_app::{AppConfig, AppService};

#[test]
fn publisher_parses_plain_text_and_preserves_good_results_on_partial_failure() {
    let mut settings = Settings {
        updates: true,
        announcements: AnnouncementMode::Important,
        ..Default::default()
    };
    let doc = json!({
        "format": "ylmcl-notices/1", "version": "9.0.0",
        "announcements": [
            {"id":"a", "title":"重要维护", "text":"第一行\n第二行", "important":true},
            {"id":"b", "title":"普通公告", "text":"普通说明"},
            {"id":"b", "title":"撞编号", "text":"不应覆盖", "important":true},
            {"title":"没有编号"}
        ]
    });
    let first = feed::publisher_items(&settings, doc.clone());
    assert_eq!(
        first
            .items
            .iter()
            .map(|i| i.title.as_str())
            .collect::<Vec<_>>(),
        ["启动器有新版 · 9.0.0", "重要维护"]
    );
    assert_eq!(first.errors.len(), 1);
    assert!(first.items[1].detail.contains('\n'));
    settings.announcements = AnnouncementMode::All;
    let all = feed::publisher_items(&settings, doc);
    assert_eq!(all.items.len(), 3);
    assert!(!all.items.iter().any(|i| i.title == "撞编号"));
    let old = feed::publisher_items(
        &settings,
        json!({
            "format": "ylmcl-notices/1", "version": "0.1.0", "announcements": []
        }),
    );
    assert!(!old.items[0].actionable);
}

#[test]
fn persisted_history_baselines_deduplicates_and_does_not_cross_issuer_sources() {
    let dir = tempfile::tempdir().unwrap();
    let initial = Settings::default();
    let settings = Settings {
        feed: "https://example.invalid/a".into(),
        updates: true,
        announcements: AnnouncementMode::All,
        releases: true,
        ..Default::default()
    };
    store::save(dir.path(), &initial, settings.clone()).unwrap();
    assert!(store::save(dir.path(), &initial, Settings::default()).is_err());
    let item = |kind, id: &str| feed::Item {
        id: id.into(),
        kind,
        title: id.into(),
        detail: String::new(),
        actionable: true,
        important: false,
    };
    let initial_items = [
        item(feed::Kind::Release, "release1"),
        item(feed::Kind::Launcher, "launcher1"),
        item(feed::Kind::Announcement, "notice1"),
    ];
    assert_eq!(
        store::remember(dir.path(), &settings, &initial_items, true).unwrap(),
        ["launcher1"]
    );
    let new_items = [
        item(feed::Kind::Release, "release2"),
        item(feed::Kind::Announcement, "notice2"),
    ];
    assert_eq!(
        store::remember(dir.path(), &settings, &new_items, true).unwrap(),
        ["release2", "notice2"]
    );
    assert!(
        store::remember(dir.path(), &settings, &new_items, true)
            .unwrap()
            .is_empty()
    );
    let next = Settings {
        feed: "https://example.invalid/b".into(),
        ..settings.clone()
    };
    store::save(dir.path(), &settings, next.clone()).unwrap();
    assert!(store::remember(dir.path(), &settings, &new_items, true).is_err());
    assert!(
        store::remember(dir.path(), &next, &new_items, true)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store::remember(dir.path(), &next, &initial_items, true).unwrap(),
        ["launcher1", "notice1"]
    );
    assert!(store::normalize_feed("http://example.invalid").is_err());
    assert!(store::normalize_feed("https://name:secret@example.invalid/").is_err());
}

#[test]
fn minecraft_manifest_keeps_running_even_without_a_publisher_address() {
    use std::{
        io::{self, Read, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let address = server.local_addr().unwrap();
    let thread = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut socket = loop {
            match server.accept() {
                Ok((socket, _)) => break socket,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("manifest was not requested: {e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut request = [0; 2048];
        let n = socket.read(&mut request).unwrap();
        assert!(request[..n].starts_with(b"GET /manifest.json "));
        let doc = json!({"versions":[
            {"id":"stale-release","type":"release","releaseTime":"2025-02-03T01:30:00+00:00"},
            {"id":"new-release","type":"release","releaseTime":"2025-02-03T01:10:00-01:00"},
            {"id":"snapshot","type":"snapshot","releaseTime":"2025-02-04T01:30:00+00:00"},
            {"id":"broken","type":"release","releaseTime":"not a date"}
        ]})
        .to_string();
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{doc}", doc.len()).unwrap();
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let settings = Settings {
        releases: true,
        snapshots: true,
        updates: true,
        ..Default::default()
    };
    let report = rt.block_on(async {
        let service = AppService::new(AppConfig {
            manifest_url: format!("http://{address}/manifest.json"),
            ..Default::default()
        })
        .unwrap();
        feed::check(&service, &settings).await
    });
    thread.join().unwrap();
    assert_eq!(
        report
            .items
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        ["new-release", "snapshot"]
    );
    assert_eq!(
        report.errors,
        ["未配置发行者通知源，未检查启动器版本或公告。"]
    );
}
