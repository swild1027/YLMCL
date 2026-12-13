use super::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::json;

fn sample() -> serde_json::Value {
    let asset = |name: &str| {
        json!({"version":"2.0.0","size":9,"sha256":"a".repeat(64),
      "url":format!("https://github.com/swild1027/YLMCL/releases/download/v2/{name}.zip")})
    };
    json!({"schema":1,"platform":"windows-x64","protocol":1,"expires":now()+600,
        "product":"2.1.0","notes":"QA","launcher":asset("launcher"),"suite":asset("suite"),
        "min_launcher":"1.2.0","min_suite":"1.3.0","launcher_sha256":"b".repeat(64),
        "supervisor_sha256":"c".repeat(64)})
}
#[test]
fn release_authority_and_expiry_are_independent_of_the_transport() {
    let seed = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let signer = Ed25519KeyPair::from_pkcs8(seed.as_ref()).unwrap();
    let key = signer.public_key().as_ref();
    let sign = |value: serde_json::Value| {
        let payload = value.to_string();
        Envelope {
            signature: hex::encode(signer.sign(payload.as_bytes())),
            payload,
        }
    };
    let mut good = sign(sample());
    assert!(good.verify(key, true).is_ok());
    assert!(good.verify(&[0; 32], true).is_err());
    good.payload.push(' ');
    assert!(good.verify(key, true).is_err());
    for (pointer, value) in [
        ("/protocol", json!(2)),
        ("/platform", json!("other")),
        ("/suite/url", json!("https://example.test/suite.zip")),
        (
            "/launcher/url",
            json!("http://github.com/swild1027/YLMCL/releases/download/v2/a.zip"),
        ),
        ("/min_launcher", json!("3.0.0")),
        ("/supervisor_sha256", json!("bad")),
    ] {
        let mut raw = sample();
        *raw.pointer_mut(pointer).unwrap() = value;
        assert!(sign(raw).verify(key, true).is_err(), "{pointer}");
    }
    let mut expired = sample();
    expired["expires"] = json!(now() - 1);
    let expired = sign(expired);
    assert!(expired.verify(key, true).is_err());
    assert!(
        expired.verify(key, false).is_ok(),
        "offline boot uses already accepted release"
    );
}
#[test]
fn only_the_two_required_components_are_selected() {
    let r: Release = serde_json::from_value(sample()).unwrap();
    for (host, suite, target, expected) in [
        ("1.0.0", None, Target::Launcher, (true, false)),
        ("2.0.0", None, Target::Launcher, (false, false)),
        ("1.2.0", None, Target::Suite, (false, true)),
        ("1.0.0", None, Target::Suite, (true, true)),
        ("1.1.0", Some("1.3.0"), Target::Launcher, (true, false)),
        ("1.1.0", Some("1.2.0"), Target::Launcher, (true, true)),
        ("2.0.0", Some("2.0.0"), Target::Suite, (false, false)),
    ] {
        let p = plan(
            &r,
            &Version::parse(host).unwrap(),
            suite.map(|s| ("id".into(), Version::parse(s).unwrap())),
            target,
        )
        .unwrap();
        assert_eq!((p.launcher, p.suite), expected);
    }
}
#[test]
fn incomplete_pair_never_replaces_an_existing_generation() {
    let r: Release = serde_json::from_value(sample()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let dir = r.slot(root.path());
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(LAUNCHER), b"original").unwrap();
    assert!(r.extract(root.path()).is_err());
    assert_eq!(fs::read(dir.join(LAUNCHER)).unwrap(), b"original");
}
