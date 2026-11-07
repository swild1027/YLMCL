//! M2 CLI argument validation. Source semantics are tested in the app crate.

use ylmcl_cli::{parse_resources_args, ResourcesAction};

fn words(raw: &[&str]) -> Vec<String> {
    raw.iter().map(|word| word.to_string()).collect()
}

#[test]
fn search_and_files_parse_their_own_required_inputs() {
    let search = parse_resources_args(&words(&[
        "search",
        "--search",
        "sodium",
        "--game-version",
        "1.20.1",
        "--loader",
        "fabric",
        "--limit",
        "10",
        "--json",
    ]))
    .unwrap();
    assert_eq!(search.action, ResourcesAction::Search);
    assert_eq!(search.search, "sodium");
    assert_eq!(search.limit, 10);
    assert!(search.json);

    let files = parse_resources_args(&words(&[
        "files",
        "--project",
        "AANobbMI",
        "--game-version",
        "1.20.1",
    ]))
    .unwrap();
    assert_eq!(files.action, ResourcesAction::Files);
    assert_eq!(files.project_id.as_deref(), Some("AANobbMI"));
}

#[test]
fn invalid_resource_arguments_are_refused() {
    for raw in [
        words(&["files", "--project", "AANobbMI"]),
        words(&["search", "--project", "AANobbMI"]),
        words(&["search", "--limit", "0"]),
        words(&["search", "--limit", "51"]),
        words(&["search", "--limit", "abc"]),
        words(&["search", "--unknown"]),
        words(&["search", "files"]),
        words(&[]),
    ] {
        assert!(
            parse_resources_args(&raw).is_err(),
            "{raw:?} must not be accepted"
        );
    }
    assert!(parse_resources_args(&words(&["--help"])).unwrap().help);
}

#[test]
fn install_requires_an_instance_a_file_and_a_data_dir() {
    let base = [
        "install",
        "--instance",
        "inst-1",
        "--project",
        "proj-1",
        "--game-version",
        "1.20.1",
        "--file-id",
        "ver-1",
        "--data-dir",
        "C:/data",
    ];
    let args = parse_resources_args(&words(&base)).unwrap();
    assert_eq!(args.action, ResourcesAction::Install);
    assert_eq!(args.instance.as_deref(), Some("inst-1"));
    assert_eq!(args.file_id.as_deref(), Some("ver-1"));
    assert!(args.data_dir.is_some());

    let without_instance = [
        "install",
        "--project",
        "p",
        "--game-version",
        "1.20.1",
        "--file-id",
        "f",
        "--data-dir",
        "d",
    ];
    assert!(parse_resources_args(&words(&without_instance)).is_err());
    let without_file = [
        "install",
        "--instance",
        "i",
        "--project",
        "p",
        "--game-version",
        "1.20.1",
        "--data-dir",
        "d",
    ];
    assert!(parse_resources_args(&words(&without_file)).is_err());
    let without_dir = [
        "install",
        "--instance",
        "i",
        "--project",
        "p",
        "--game-version",
        "1.20.1",
        "--file-id",
        "f",
    ];
    assert!(parse_resources_args(&words(&without_dir)).is_err());

    let bad_sha1 = format!("{:0>41}", "a");
    let bad = words(&[
        "install",
        "--instance",
        "i",
        "--project",
        "p",
        "--game-version",
        "1.20.1",
        "--file-id",
        "f",
        "--data-dir",
        "d",
        "--sha1",
        &bad_sha1,
    ]);
    assert!(parse_resources_args(&bad).is_err(), "a bad sha1 is refused");
}

#[test]
fn managed_file_actions_take_a_receipt_not_a_project() {
    let listed =
        parse_resources_args(&words(&["installed", "--data-dir", "d", "--instance", "i"])).unwrap();
    assert_eq!(listed.action, ResourcesAction::Installed);
    assert!(listed.receipt.is_none());
    let worlds =
        parse_resources_args(&words(&["worlds", "--data-dir", "d", "--instance", "i"])).unwrap();
    assert_eq!(worlds.action, ResourcesAction::Worlds);
    assert!(worlds.receipt.is_none());

    for (action, flag) in [
        ("remove", "--receipt"),
        ("enable", "--receipt"),
        ("disable", "--receipt"),
    ] {
        let args = parse_resources_args(&words(&[
            action,
            "--data-dir",
            "d",
            "--instance",
            "i",
            flag,
            "r",
        ]))
        .unwrap();
        assert_eq!(args.receipt.as_deref(), Some("r"), "{action}");

        let missing = words(&[action, "--data-dir", "d", "--instance", "i"]);
        assert!(
            parse_resources_args(&missing).is_err(),
            "{action} needs {flag}"
        );

        let wrong = words(&[
            action,
            "--data-dir",
            "d",
            "--instance",
            "i",
            flag,
            "r",
            "--project",
            "p",
        ]);
        assert!(
            parse_resources_args(&wrong).is_err(),
            "{action} takes no project"
        );
    }
}

#[test]
fn a_modpack_request_names_the_pack_file_only() {
    let args = parse_resources_args(&words(&[
        "pack",
        "--data-dir",
        "d",
        "--project",
        "p",
        "--file-id",
        "f",
        "--name",
        "Pack",
    ]))
    .unwrap();
    assert_eq!(args.action, ResourcesAction::Pack);
    assert_eq!(args.name.as_deref(), Some("Pack"));

    let missing = words(&["pack", "--data-dir", "d", "--project", "p"]);
    assert!(parse_resources_args(&missing).is_err());

    let over_specified = words(&[
        "pack",
        "--data-dir",
        "d",
        "--project",
        "p",
        "--file-id",
        "f",
        "--game-version",
        "1.20.1",
    ]);
    assert!(
        parse_resources_args(&over_specified).is_err(),
        "the pack owns its game version"
    );
}
