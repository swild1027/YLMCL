use std::path::PathBuf;

use serde_json::json;
use ylmcl_cli::{
    classify, event_to_json, failure_line, outcome_to_json, parse_args, prepare_game_dir, CliError,
    Command, ConcurrencyRequest, DownloadSourceMode, TerminalGate, TerminalKind, EXIT_ARGS,
    EXIT_INSTALL,
};
use ylmcl_core::FileRole;
use ylmcl_orchestrator::{
    ConcurrencyAction, ConcurrencyDecision, ConcurrencyReport, InstallEvent, InstallOutcome,
    InstallState, Sha1Hex, SkipReason, WindowMetrics,
};
use ylmcl_storage::RecoveryReport;

fn argv(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn test_root(name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("test-tmp")
        .join(format!("cli-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create test root");
    root
}

#[test]
fn task_cli_reports_history_issues_without_hiding_valid_service_state() {
    let root = test_root("tasks-history");
    std::fs::create_dir_all(root.join("acquisition/tasks")).unwrap();
    std::fs::write(
        root.join("acquisition/tasks/broken.json"),
        b"{broken checkpoint",
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ylmcl-cli"))
        .args(["tasks", "list", "--data-dir"])
        .arg(&root)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let list: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(list["tasks"].as_array().unwrap().is_empty());
    assert_eq!(list["issues"].as_array().unwrap().len(), 1);
    assert_eq!(
        std::fs::read(root.join("acquisition/tasks/broken.json")).unwrap(),
        b"{broken checkpoint"
    );
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ylmcl-cli"))
        .args(["tasks", "continue", "--data-dir"])
        .arg(&root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(EXIT_ARGS));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--id is required"));
}

#[test]
fn missing_version_is_a_usage_error() {
    let error = parse_args(&argv(&["install", "--game-dir", "C:/game"])).unwrap_err();
    assert!(matches!(error, CliError::Args(_)));
    assert_eq!(error.exit_code(), EXIT_ARGS);
}

#[test]
fn missing_game_dir_is_a_usage_error() {
    let error = parse_args(&argv(&["install", "--version", "1.8.9"])).unwrap_err();
    assert_eq!(error.exit_code(), EXIT_ARGS);
}

#[test]
fn unknown_argument_is_a_usage_error() {
    let error = parse_args(&argv(&[
        "install",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--wat",
    ]))
    .unwrap_err();
    assert_eq!(error.exit_code(), EXIT_ARGS);
}

#[test]
fn parses_the_documented_command_shape() {
    let parsed = parse_args(&argv(&[
        "install",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--json",
        "--assets-base",
        "https://example.invalid/assets",
        "--cache",
        "C:/cache",
        "--lock-timeout",
        "7",
    ]))
    .expect("arguments parse");

    assert_eq!(parsed.version, "1.8.9");
    assert_eq!(parsed.game_dir, PathBuf::from("C:/game"));
    assert!(parsed.json);
    assert_eq!(
        parsed.assets_base.as_deref(),
        Some("https://example.invalid/assets")
    );
    assert_eq!(parsed.cache, Some(PathBuf::from("C:/cache")));
    assert_eq!(parsed.lock_timeout.as_secs(), 7);
    assert_eq!(
        parsed.concurrency, None,
        "no flag means the built-in fixed default"
    );
}

#[test]
fn download_source_accepts_three_values_and_defaults_to_none() {
    let default = parse_args(&argv(&[
        "install",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
    ]))
    .expect("arguments parse");
    assert_eq!(default.download_source, None);
    for (raw, mode) in [
        ("auto", DownloadSourceMode::Auto),
        ("official", DownloadSourceMode::Official),
        ("bmclapi", DownloadSourceMode::Bmclapi),
    ] {
        let parsed = parse_args(&argv(&[
            "install",
            "--version",
            "1.8.9",
            "--game-dir",
            "C:/game",
            "--download-source",
            raw,
        ]))
        .expect("source parses");
        assert_eq!(parsed.download_source, Some(mode));
    }
    assert!(parse_args(&argv(&[
        "install",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--download-source",
        "mirror",
    ]))
    .is_err());
}

#[test]
fn concurrency_accepts_a_fixed_level_or_auto() {
    let fixed = parse_args(&argv(&[
        "install",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--concurrency",
        "24",
    ]))
    .expect("fixed level parses");
    assert_eq!(fixed.concurrency, Some(ConcurrencyRequest::Fixed(24)));

    let auto = parse_args(&argv(&[
        "install",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--concurrency",
        "auto",
    ]))
    .expect("auto parses");
    assert_eq!(auto.concurrency, Some(ConcurrencyRequest::Auto));

    for (preset, level) in [("low", 32), ("balanced", 64), ("fast", 128), ("max", 256)] {
        let parsed = parse_args(&argv(&[
            "install",
            "--version",
            "1.8.9",
            "--game-dir",
            "C:/game",
            "--concurrency",
            preset,
        ]))
        .expect("preset parses");
        assert_eq!(
            parsed.concurrency,
            Some(ConcurrencyRequest::Fixed(level)),
            "{preset} must map to {level}"
        );
    }

    let error = parse_args(&argv(&[
        "install",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--concurrency",
        "0",
    ]))
    .unwrap_err();
    assert_eq!(error.exit_code(), EXIT_ARGS);

    let error = parse_args(&argv(&[
        "install",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--concurrency",
        "257",
    ]))
    .unwrap_err();
    assert_eq!(error.exit_code(), EXIT_ARGS);
}

#[test]
fn unwritable_game_dir_is_an_install_error() {
    let root = test_root("unwritable");
    let file = root.join("not-a-directory");
    std::fs::write(&file, b"occupied").expect("write file");

    let error = prepare_game_dir(&file).unwrap_err();
    assert!(matches!(error, CliError::Install(_)));
    assert_eq!(error.exit_code(), EXIT_INSTALL);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn prepare_game_dir_creates_missing_directories() {
    let root = test_root("creates");
    let game = root.join("new").join("game");
    let prepared = prepare_game_dir(&game).expect("creates directories");
    assert!(prepared.is_absolute());
    assert!(game.is_dir());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn planned_event_carries_the_game_assets_dir() {
    let event = InstallEvent::Planned {
        files: 3,
        bytes: 42,
        asset_objects: 7,
    };
    assert_eq!(
        event_to_json(&event, &PathBuf::from("C:/game/assets")),
        json!({
            "event": "planned",
            "files": 3,
            "bytes": 42,
            "asset_objects": 7,
            "assets_dir": "C:/game/assets",
        })
    );
}

#[test]
fn concurrency_event_carries_the_window_trace() {
    let event = InstallEvent::Concurrency(ConcurrencyDecision {
        origin: "https://example.test".into(),
        from: 16,
        to: 32,
        action: ConcurrencyAction::Ramp,
        reason: "throughput improved".to_string(),
        metrics: WindowMetrics {
            queued_requests: 16,
            rate_limited: false,
            downloads: 8,
            bytes: 2_000_000,
            attempts: 9,
            retries: 1,
            failures: 1,
            local_nanos: 250_000_000,
            download_nanos: 1_000_000_000,
            elapsed_nanos: 4_000_000_000,
        },
        throughput_bps: 500_000,
        retry_rate_ppm: 111_111,
        local_share_ppm: 62_500,
    });
    assert_eq!(
        event_to_json(&event, &PathBuf::from("C:/game/assets")),
        json!({
            "event": "concurrency",
            "from": 16,
            "to": 32,
            "action": "ramp",
            "reason": "throughput improved",
            "throughput_bps": 500_000,
            "retry_rate_ppm": 111_111,
            "local_share_ppm": 62_500,
            "window": {
                "downloads": 8,
                "bytes": 2_000_000,
                "attempts": 9,
                "retries": 1,
                "failures": 1,
                "local_ms": 250,
                "download_ms": 1000,
                "elapsed_ms": 4_000,
            },
        })
    );
}

#[test]
fn outcome_serializes_to_the_done_contract() {
    let outcome = InstallOutcome {
        transaction_id: "tx-1".to_string(),
        marker: PathBuf::from("C:/game/versions/1.8.9/.ylmcl/installed.json"),
        recovery: RecoveryReport {
            cleaned: 1,
            rolled_back: 2,
            skipped: 3,
            outcomes: Vec::new(),
        },
        files_installed: 4,
        files_skipped: 5,
        skipped_by_reason: ylmcl_orchestrator::SkipCounts {
            already_valid: 3,
            duplicate_target: 2,
            duplicate_content: 0,
        },
        bytes_downloaded: 6,
        asset_objects: 7,
        tail_transfers: vec![],
        concurrency: ConcurrencyReport::fixed(16, "test fixture"),
        quarantined: Vec::new(),
        quarantine_left_behind: Vec::new(),
    };

    assert_eq!(
        outcome_to_json(&outcome),
        json!({
            "transaction_id": "tx-1",
            "marker": "C:/game/versions/1.8.9/.ylmcl/installed.json",
            "recovery": {
                "cleaned": 1,
                "rolled_back": 2,
                "skipped": 3,
            },
            "files_installed": 4,
            "files_skipped": 5,
            "skipped_by_reason": {
                "already_valid": 3,
                "duplicate_target": 2,
                "duplicate_content": 0,
            },
            "bytes_downloaded": 6,
            "asset_objects": 7,
            "tail_transfers": [],
            "concurrency": {
                "initial": 16,
                "final_level": 16,
                "note": "test fixture",
                "windows": [],
            },
            "quarantined": [],
            "quarantine_left_behind": [],
        })
    );
}

#[test]
fn a_failed_event_consumes_the_terminal_line() {
    let gate = TerminalGate::default();
    gate.observe(&InstallEvent::Failed {
        message: "boom".to_string(),
        failures: 0,
        circuit_breaker: None,
    });
    assert!(gate.emitted());
    assert!(!gate.claim());
}

#[test]
fn a_rebuilt_gate_from_an_observed_failure_claims_nothing() {
    let gate = TerminalGate::from_observed(true);
    assert!(gate.emitted());
    assert!(!gate.claim());
    assert!(!gate.claim());
}

#[test]
fn a_rebuilt_gate_from_an_observed_clean_run_claims_exactly_once() {
    let gate = TerminalGate::from_observed(false);
    assert!(!gate.emitted());
    assert!(gate.claim());
    assert!(!gate.claim());
}

#[test]
fn every_install_event_is_classified_explicitly_and_only_failed_is_terminal() {
    let hash = Sha1Hex::parse("a".repeat(40)).expect("valid sha1");
    let events = vec![
        InstallEvent::StateChanged(InstallState::Planning),
        InstallEvent::Recovery(RecoveryReport::default()),
        InstallEvent::Planned {
            files: 1,
            bytes: 2,
            asset_objects: 3,
        },
        InstallEvent::SidecarResolved {
            url: "https://example.test/sidecar".to_string(),
            sha1: hash.clone(),
        },
        InstallEvent::FileStarted {
            logical_name: None,
            id: 1,
            role: FileRole::ClientJar,
            target: PathBuf::from("client.jar"),
            total: Some(2),
        },
        InstallEvent::FileStaged {
            id: 1,
            target: PathBuf::from("client.jar"),
        },
        InstallEvent::FileSkipped {
            id: 1,
            target: PathBuf::from("client.jar"),
            reason: SkipReason::AlreadyValid,
        },
        InstallEvent::FileFailed {
            target: PathBuf::from("client.jar"),
            message: "boom".to_string(),
        },
        InstallEvent::FileSource {
            target: PathBuf::from("client.jar"),
            source_index: 1,
            url: "https://mirror.test/client.jar".to_string(),
            attempts: 1,
        },
        InstallEvent::RetryStarted { files: 3 },
        InstallEvent::NativesExtracted {
            archive: hash,
            files: 1,
        },
        InstallEvent::NativesReused {
            files: 1,
            bytes: 42,
        },
        InstallEvent::Concurrency(ConcurrencyDecision {
            origin: "https://example.test".into(),
            from: 16,
            to: 32,
            action: ConcurrencyAction::Ramp,
            reason: "fixture".to_string(),
            metrics: WindowMetrics::default(),
            throughput_bps: 0,
            retry_rate_ppm: 0,
            local_share_ppm: 0,
        }),
        InstallEvent::Committed {
            transaction_id: "tx-1".to_string(),
            marker: PathBuf::from("marker.json"),
        },
        InstallEvent::Failed {
            message: "boom".to_string(),
            failures: 0,
            circuit_breaker: None,
        },
    ];
    let terminal = events
        .iter()
        .filter(|event| classify(event) == TerminalKind::Terminal)
        .count();
    assert_eq!(terminal, 1, "only Failed may be terminal");
    assert_eq!(
        classify(events.last().expect("failed is last")),
        TerminalKind::Terminal
    );
}

#[test]
fn the_fallback_source_and_the_retry_round_are_small_non_terminal_events() {
    let source = InstallEvent::FileSource {
        target: PathBuf::from("libraries/a.jar"),
        source_index: 1,
        url: "https://mirror.test/maven/a.jar".to_string(),
        attempts: 2,
    };
    let source_json = event_to_json(&source, std::path::Path::new("assets"));
    assert_eq!(source_json["event"], "file_source");
    assert_eq!(source_json["source_index"], 1);
    assert_eq!(source_json["attempts"], 2);
    assert_eq!(classify(&source), TerminalKind::NotTerminal);

    let retry = InstallEvent::RetryStarted { files: 3 };
    let retry_json = event_to_json(&retry, std::path::Path::new("assets"));
    assert_eq!(retry_json, json!({"event": "retry_started", "files": 3}));
    assert_eq!(classify(&retry), TerminalKind::NotTerminal);
}

#[test]
fn a_file_failure_is_its_own_small_event() {
    let event = InstallEvent::FileFailed {
        target: PathBuf::from(format!("versions/{}/client.jar", "很长的目录".repeat(400))),
        message: "下载失败".repeat(2_000),
    };
    let line =
        serde_json::to_string(&event_to_json(&event, std::path::Path::new("assets"))).unwrap();
    assert!(line.contains("\"event\":\"file_failed\""), "{line}");
    assert!(line.len() < 4096, "one event line was {} bytes", line.len());
}

#[test]
fn the_terminal_failure_line_carries_a_programmatic_circuit_marker_and_stays_small() {
    let event = InstallEvent::Failed {
        message: format!(
            "109 file(s) failed; the install was not committed; stopped early by the failure circuit breaker: {}",
            "10 consecutive files failed; ".repeat(100)
        ),
        failures: 109,
        circuit_breaker: Some("10 consecutive files failed".to_string()),
    };
    let line =
        serde_json::to_string(&event_to_json(&event, std::path::Path::new("assets"))).unwrap();
    assert!(line.contains("\"failures\":109"), "{line}");
    assert!(
        line.contains("\"circuit_breaker\":\"10 consecutive files failed\""),
        "{line}"
    );
    assert!(line.len() < 4096, "one event line was {} bytes", line.len());
}

#[test]
fn the_cli_serializer_is_the_shared_contract_serializer() {
    let event = InstallEvent::StateChanged(InstallState::Downloading);
    let assets = std::path::Path::new("assets");
    assert_eq!(
        event_to_json(&event, assets),
        ylmcl_app::install_events::event_to_json(&event, assets),
        "the CLI must call the contract, not a second copy"
    );
    assert_eq!(
        failure_line("bad argument"),
        ylmcl_app::install_events::failure_line("bad argument")
    );
}

#[test]
fn only_one_terminal_line_can_be_claimed() {
    let gate = TerminalGate::default();
    assert!(gate.claim());
    assert!(!gate.claim());
}

#[test]
fn an_argument_error_with_json_writes_exactly_one_failed_line() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ylmcl-cli"))
        .args(["install", "--json", "--wat"])
        .output()
        .expect("run the cli");
    assert_eq!(output.status.code(), Some(EXIT_ARGS));
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    let lines: Vec<&str> = stdout.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(lines.len(), 1, "stdout was {stdout:?}");
    let value: serde_json::Value = serde_json::from_str(lines[0]).expect("json line");
    assert_eq!(value["event"], "failed");
}

#[test]
fn the_launch_command_parses_its_own_flags() {
    let args = parse_args(&argv(&[
        "launch",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--java",
        "C:/jdk/bin/java.exe",
        "--player-name",
        "Swild",
        "--memory-mb",
        "4096",
        "--wait",
        "--timeout",
        "20000",
        "--json",
    ]))
    .expect("launch arguments parse");
    assert_eq!(args.command, Command::Launch);
    assert_eq!(args.version, "1.8.9");
    assert_eq!(args.java, Some(PathBuf::from("C:/jdk/bin/java.exe")));
    assert_eq!(args.player_name.as_deref(), Some("Swild"));
    assert_eq!(args.memory_mb, Some(4096));
    assert!(args.wait);
    assert_eq!(args.timeout_ms, Some(20_000));
    assert!(args.json);
}

#[test]
fn a_timeout_without_wait_is_rejected_instead_of_silently_ignored() {
    let error = parse_args(&argv(&[
        "launch",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--timeout",
        "20000",
    ]))
    .unwrap_err();
    assert!(error.to_string().contains("--wait"), "{error}");
}

#[test]
fn install_flags_are_refused_by_launch() {
    let error = parse_args(&argv(&[
        "launch",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--concurrency",
        "8",
    ]))
    .expect_err("launch must not silently accept an install flag");
    assert!(error.to_string().contains("--concurrency"), "{error}");
    assert_eq!(error.exit_code(), EXIT_ARGS);
}

#[test]
fn launch_flags_are_refused_by_install() {
    let error = parse_args(&argv(&[
        "install",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
        "--wait",
    ]))
    .expect_err("install must not silently accept a launch flag");
    assert_eq!(error.exit_code(), EXIT_ARGS);
}

#[test]
fn a_command_must_be_named_and_named_once() {
    let error = parse_args(&argv(&["--version", "1.8.9", "--game-dir", "C:/game"]))
        .expect_err("a command is required");
    assert!(error.to_string().contains("install or launch"), "{error}");
    let error = parse_args(&argv(&[
        "install",
        "launch",
        "--version",
        "1.8.9",
        "--game-dir",
        "C:/game",
    ]))
    .expect_err("two commands are ambiguous");
    assert!(error.to_string().contains("exactly one command"), "{error}");
}
