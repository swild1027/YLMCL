//! M5-2B-1 CLI catalog: argument validation and a controlled end-to-end call
//! through the built binary. Real public-source evidence is reported
//! separately from these local-fixture results.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;

use serde_json::{json, Value};
use ylmcl_cli::{parse_catalog_args, CatalogAction};
use ylmcl_contract::GameReleaseChannel;

fn words(raw: &[&str]) -> Vec<String> {
    raw.iter().map(|word| word.to_string()).collect()
}

#[test]
fn games_and_components_parse_their_own_flags() {
    let games = parse_catalog_args(&words(&[
        "games",
        "--channel",
        "release",
        "--limit",
        "3",
        "--json",
    ]))
    .unwrap();
    assert_eq!(games.action, CatalogAction::Games);
    assert_eq!(games.channel, Some(GameReleaseChannel::Release));
    assert_eq!(games.limit, Some(3));
    assert!(games.json);

    let components = parse_catalog_args(&words(&[
        "components",
        "--game-version",
        "1.20.1",
        "--component-id",
        "fabric",
        "--component-id",
        "quilt",
    ]))
    .unwrap();
    assert_eq!(components.action, CatalogAction::Components);
    assert_eq!(components.game_version.as_deref(), Some("1.20.1"));
    assert_eq!(components.component_ids, vec!["fabric", "quilt"]);
}

#[test]
fn invalid_catalog_arguments_are_refused_instead_of_guessed() {
    for raw in [
        words(&["components"]),
        words(&["games", "--game-version", "1.20.1"]),
        words(&["games", "--channel", "preview"]),
        words(&["games", "--limit", "0"]),
        words(&["games", "--limit", "1001"]),
        words(&[
            "components",
            "--game-version",
            "1.20.1",
            "--channel",
            "release",
        ]),
        words(&["games", "--unknown"]),
        words(&["games", "components"]),
    ] {
        assert!(
            parse_catalog_args(&raw).is_err(),
            "{raw:?} must not be accepted"
        );
    }
    assert!(parse_catalog_args(&words(&["--help"])).unwrap().help);
}

/// A tiny std-only HTTP fixture so the CLI test needs no extra dev-dependency.
fn spawn_server(routes: HashMap<String, (u16, String)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                break;
            };
            let mut buffer = [0_u8; 2048];
            let read = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]);
            let path = request
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/")
                .to_string();
            let (status, body) = routes
                .get(&path)
                .cloned()
                .unwrap_or((404_u16, "not found".to_string()));
            let reason = if status == 200 { "OK" } else { "Error" };
            let head = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body.as_bytes());
        }
    });
    format!("http://{address}")
}

fn manifest() -> String {
    json!({
        "latest": {"release": "1.20.1", "snapshot": "26w01a"},
        "versions": [
            {
                "id": "1.20.1", "type": "release",
                "url": "https://example.test/1.20.1.json",
                "releaseTime": "2023-06-12T08:59:15+00:00"
            },
            {
                "id": "26w01a", "type": "snapshot",
                "url": "https://example.test/26w01a.json",
                "releaseTime": "2026-01-07T12:00:00+00:00"
            }
        ]
    })
    .to_string()
}

#[test]
fn the_catalog_games_command_prints_the_real_service_dto() {
    let mut routes = HashMap::new();
    routes.insert("/manifest.json".into(), (200, manifest()));
    let base = spawn_server(routes);
    let output = Command::new(env!("CARGO_BIN_EXE_ylmcl-cli"))
        .args([
            "catalog",
            "games",
            "--manifest-url",
            &format!("{base}/manifest.json"),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["source_id"], "mojang-version-manifest-v2");
    assert_eq!(value["versions"].as_array().unwrap().len(), 2);
    assert_eq!(value["versions"][0]["id"], "26w01a");
    assert_eq!(value["latest_release"], "1.20.1");
}

#[test]
fn a_failed_manifest_is_a_cli_error_not_an_empty_catalog_dto() {
    let mut routes = HashMap::new();
    routes.insert("/manifest.json".into(), (500, "unavailable".into()));
    let base = spawn_server(routes);
    let output = Command::new(env!("CARGO_BIN_EXE_ylmcl-cli"))
        .args([
            "catalog",
            "games",
            "--manifest-url",
            &format!("{base}/manifest.json"),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("\"versions\""),
        "no empty catalog: {stdout}"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("error:"),
        "the failure is visible on stderr"
    );
}
