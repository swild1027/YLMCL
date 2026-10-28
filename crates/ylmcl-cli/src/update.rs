//! The update-check contract for the Rust launcher line.
//!
//! This module is deliberately not wired into startup or the CLI: round 11
//! only fixes the schema, the version comparison, and the four distinguishable
//! outcomes. Fetching `update.json` and the UI stay for a later round.
//!
//! Format failures are loud (an `Err`); a transport failure is the only
//! outcome a caller may handle silently.

use std::cmp::Ordering;
use std::fmt;

use serde_json::Value;

use crate::version::PRODUCT;

pub const SCHEMA: u64 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: Version,
    pub url: String,
    pub sha256: String,
    pub signature: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchFailure {
    /// A transport or server availability problem. The only silent outcome.
    Network(String),
    RateLimited {
        retry_after_seconds: Option<u64>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    UpToDate {
        current: Version,
    },
    Available {
        current: Version,
        version: Version,
        url: String,
        sha256: String,
        signature: Option<String>,
        notes: Option<String>,
    },
    CheckFailed {
        reason: String,
    },
    RateLimited {
        retry_after_seconds: Option<u64>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    InvalidJson(String),
    UnsupportedSchema(u64),
    WrongProduct { expected: String, actual: String },
    MissingString(&'static str),
    InvalidVersion(String),
    InvalidUrl,
    InvalidSha256(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(reason) => write!(f, "update manifest is not valid json: {reason}"),
            Self::UnsupportedSchema(schema) => {
                write!(
                    f,
                    "update manifest schema {schema} is not supported; expected {SCHEMA}"
                )
            }
            Self::WrongProduct { expected, actual } => write!(
                f,
                "update manifest is for product {actual:?}, expected {expected:?}"
            ),
            Self::MissingString(field) => {
                write!(f, "update manifest has no string field {field:?}")
            }
            Self::InvalidVersion(raw) => write!(f, "update manifest version {raw:?} is invalid"),
            Self::InvalidUrl => write!(f, "update manifest url must be an https url"),
            Self::InvalidSha256(raw) => {
                write!(
                    f,
                    "update manifest sha256 {raw:?} is not a 64-digit hex string"
                )
            }
        }
    }
}

pub fn parse_manifest(bytes: &[u8]) -> Result<UpdateManifest, UpdateError> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| UpdateError::InvalidJson(error.to_string()))?;
    let object = value
        .as_object()
        .ok_or_else(|| UpdateError::InvalidJson("manifest is not a json object".to_string()))?;
    let schema = object
        .get("schema")
        .and_then(Value::as_u64)
        .ok_or(UpdateError::MissingString("schema"))?;
    if schema != SCHEMA {
        return Err(UpdateError::UnsupportedSchema(schema));
    }
    let product = object
        .get("product")
        .and_then(Value::as_str)
        .ok_or(UpdateError::MissingString("product"))?;
    if product != PRODUCT {
        return Err(UpdateError::WrongProduct {
            expected: PRODUCT.to_string(),
            actual: product.to_string(),
        });
    }
    let raw_version = object
        .get("version")
        .and_then(Value::as_str)
        .ok_or(UpdateError::MissingString("version"))?;
    let version = Version::parse(raw_version)?;
    let url = object
        .get("url")
        .and_then(Value::as_str)
        .ok_or(UpdateError::InvalidUrl)?;
    if !url.starts_with("https://") || url["https://".len()..].trim().is_empty() {
        return Err(UpdateError::InvalidUrl);
    }
    let sha256 = object
        .get("sha256")
        .and_then(Value::as_str)
        .ok_or(UpdateError::MissingString("sha256"))?;
    if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(UpdateError::InvalidSha256(sha256.to_string()));
    }
    let signature = match object.get("signature") {
        None => None,
        Some(Value::String(signature)) => Some(signature.clone()),
        Some(_) => return Err(UpdateError::MissingString("signature")),
    };
    let notes = match object.get("notes") {
        None => None,
        Some(Value::String(notes)) => Some(notes.clone()),
        Some(_) => return Err(UpdateError::MissingString("notes")),
    };
    Ok(UpdateManifest {
        version,
        url: url.to_string(),
        sha256: sha256.to_string(),
        signature,
        notes,
    })
}

/// Evaluate one update check. Transport failures and rate limiting are normal
/// outcomes; an unreadable manifest is an error the caller must surface.
pub fn evaluate(
    fetched: Result<Vec<u8>, FetchFailure>,
    current: &str,
) -> Result<UpdateOutcome, UpdateError> {
    let current = Version::parse(current)?;
    let bytes = match fetched {
        Ok(bytes) => bytes,
        Err(FetchFailure::Network(reason)) => {
            return Ok(UpdateOutcome::CheckFailed { reason });
        }
        Err(FetchFailure::RateLimited {
            retry_after_seconds,
        }) => {
            return Ok(UpdateOutcome::RateLimited {
                retry_after_seconds,
            });
        }
    };
    let manifest = parse_manifest(&bytes)?;
    if manifest.version <= current {
        Ok(UpdateOutcome::UpToDate { current })
    } else {
        Ok(UpdateOutcome::Available {
            current,
            version: manifest.version,
            url: manifest.url,
            sha256: manifest.sha256,
            signature: manifest.signature,
            notes: manifest.notes,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    numbers: Vec<u64>,
    prerelease: Vec<Identifier>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Identifier {
    Numeric(u64),
    Text(String),
}

impl Version {
    pub fn parse(raw: &str) -> Result<Self, UpdateError> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err(UpdateError::InvalidVersion(raw.to_string()));
        }
        let without_build = raw.split('+').next().unwrap_or(raw);
        let (core, prerelease) = match without_build.split_once('-') {
            Some((core, prerelease)) => (core, Some(prerelease)),
            None => (without_build, None),
        };
        let mut numbers = Vec::new();
        for part in core.split('.') {
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(UpdateError::InvalidVersion(raw.to_string()));
            }
            if part.len() > 1 && part.starts_with('0') {
                return Err(UpdateError::InvalidVersion(raw.to_string()));
            }
            let number = part
                .parse::<u64>()
                .map_err(|_| UpdateError::InvalidVersion(raw.to_string()))?;
            numbers.push(number);
        }
        if numbers.is_empty() {
            return Err(UpdateError::InvalidVersion(raw.to_string()));
        }
        let mut identifiers = Vec::new();
        if let Some(prerelease) = prerelease {
            if prerelease.is_empty() {
                return Err(UpdateError::InvalidVersion(raw.to_string()));
            }
            for part in prerelease.split('.') {
                if part.is_empty() {
                    return Err(UpdateError::InvalidVersion(raw.to_string()));
                }
                if part.bytes().all(|byte| byte.is_ascii_digit()) {
                    if part.len() > 1 && part.starts_with('0') {
                        return Err(UpdateError::InvalidVersion(raw.to_string()));
                    }
                    let number = part
                        .parse::<u64>()
                        .map_err(|_| UpdateError::InvalidVersion(raw.to_string()))?;
                    identifiers.push(Identifier::Numeric(number));
                } else if part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                {
                    identifiers.push(Identifier::Text(part.to_string()));
                } else {
                    return Err(UpdateError::InvalidVersion(raw.to_string()));
                }
            }
        }
        Ok(Self {
            numbers,
            prerelease: identifiers,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let core = self
            .numbers
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(".");
        write!(f, "{core}")?;
        if !self.prerelease.is_empty() {
            let pre = self
                .prerelease
                .iter()
                .map(|identifier| match identifier {
                    Identifier::Numeric(value) => value.to_string(),
                    Identifier::Text(value) => value.clone(),
                })
                .collect::<Vec<_>>()
                .join(".");
            write!(f, "-{pre}")?;
        }
        Ok(())
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let width = self.numbers.len().max(other.numbers.len());
        for index in 0..width {
            let left = self.numbers.get(index).copied().unwrap_or(0);
            let right = other.numbers.get(index).copied().unwrap_or(0);
            match left.cmp(&right) {
                Ordering::Equal => {}
                other => return other,
            }
        }
        match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => compare_prerelease(&self.prerelease, &other.prerelease),
        }
    }
}

fn compare_prerelease(left: &[Identifier], right: &[Identifier]) -> Ordering {
    for (a, b) in left.iter().zip(right.iter()) {
        let order = match (a, b) {
            (Identifier::Numeric(a), Identifier::Numeric(b)) => a.cmp(b),
            (Identifier::Numeric(_), Identifier::Text(_)) => Ordering::Less,
            (Identifier::Text(_), Identifier::Numeric(_)) => Ordering::Greater,
            (Identifier::Text(a), Identifier::Text(b)) => a.cmp(b),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn manifest_full(
        product: &str,
        version: &str,
        url: Value,
        sha256: Value,
        signature: Option<Value>,
    ) -> Vec<u8> {
        let mut value = json!({
            "schema": 1,
            "product": product,
            "version": version,
            "url": url,
            "sha256": sha256,
        });
        if let Some(signature) = signature {
            value["signature"] = signature;
        }
        serde_json::to_vec(&value).expect("serialize")
    }

    fn manifest(product: &str, version: &str, url: Value) -> Vec<u8> {
        manifest_full(product, version, url, json!(SHA256), None)
    }

    #[test]
    fn versions_compare_in_a_table() {
        let cases = [
            ("1.10.0", "1.9.0", Ordering::Greater),
            ("1.0.0", "1.0", Ordering::Equal),
            ("0.2.0-beta.2", "0.2.0", Ordering::Less),
            ("0.2.0-beta.10", "0.2.0-beta.2", Ordering::Greater),
            ("1.0.0-alpha", "1.0.0-alpha.1", Ordering::Less),
            ("1.0.0-alpha.1", "1.0.0-alpha.beta", Ordering::Less),
            ("2.0.0", "1.99.99", Ordering::Greater),
            ("1.0.0+build.7", "1.0.0", Ordering::Equal),
        ];
        for (left, right, expected) in cases {
            let left = Version::parse(left).expect("left parses");
            let right = Version::parse(right).expect("right parses");
            assert_eq!(left.cmp(&right), expected, "{left} vs {right}");
        }
        assert!(Version::parse("1..2").is_err());
        assert!(Version::parse("v1.0").is_err());
        assert!(Version::parse("1.0.0-01").is_err());
    }

    #[test]
    fn bad_manifests_are_loud_errors() {
        let cases: Vec<Vec<u8>> = vec![
            b"{".to_vec(),
            serde_json::to_vec(&json!({"schema": 2, "product": PRODUCT, "version": "0.2.0", "url": "https://example.test", "sha256": SHA256})).unwrap(),
            manifest("other-launcher", "0.2.0", json!("https://example.test")),
            serde_json::to_vec(&json!({"schema": 1, "product": PRODUCT, "url": "https://example.test", "sha256": SHA256})).unwrap(),
            manifest(PRODUCT, "not-a-version", json!("https://example.test")),
            manifest(PRODUCT, "0.2.0", json!(42)),
        ];
        for (index, bytes) in cases.iter().enumerate() {
            assert!(
                parse_manifest(bytes).is_err(),
                "bad manifest {index} was accepted"
            );
        }
    }

    #[test]
    fn an_http_manifest_url_is_rejected() {
        let bytes = manifest(PRODUCT, "0.2.0", json!("http://example.test/0.2.0"));
        let error = parse_manifest(&bytes).unwrap_err();
        assert!(matches!(error, UpdateError::InvalidUrl), "{error:?}");
    }

    #[test]
    fn a_manifest_without_sha256_is_rejected() {
        let bytes = serde_json::to_vec(&json!({
            "schema": 1,
            "product": PRODUCT,
            "version": "0.2.0",
            "url": "https://example.test/0.2.0",
        }))
        .unwrap();
        let error = parse_manifest(&bytes).unwrap_err();
        assert!(
            matches!(error, UpdateError::MissingString("sha256")),
            "{error:?}"
        );
    }

    #[test]
    fn signature_is_optional_but_must_be_a_string() {
        let unsigned = manifest(PRODUCT, "0.2.0", json!("https://example.test/0.2.0"));
        let parsed = parse_manifest(&unsigned).unwrap();
        assert_eq!(parsed.signature, None);
        assert_eq!(parsed.sha256, SHA256);

        let signed = manifest_full(
            PRODUCT,
            "0.2.0",
            json!("https://example.test/0.2.0"),
            json!(SHA256),
            Some(json!("signature-bytes")),
        );
        assert_eq!(
            parse_manifest(&signed).unwrap().signature.as_deref(),
            Some("signature-bytes")
        );

        let bad = manifest_full(
            PRODUCT,
            "0.2.0",
            json!("https://example.test/0.2.0"),
            json!(SHA256),
            Some(json!(7)),
        );
        let error = parse_manifest(&bad).unwrap_err();
        assert!(
            matches!(error, UpdateError::MissingString("signature")),
            "{error:?}"
        );
    }

    #[test]
    fn a_sha256_that_is_not_64_hex_digits_is_rejected() {
        let too_long = format!("{SHA256}g");
        for bad in ["abc", &SHA256[1..], too_long.as_str()] {
            let bytes = manifest_full(
                PRODUCT,
                "0.2.0",
                json!("https://example.test/0.2.0"),
                json!(bad),
                None,
            );
            let error = parse_manifest(&bytes).unwrap_err();
            assert!(matches!(error, UpdateError::InvalidSha256(_)), "{error:?}");
        }
    }

    #[test]
    fn a_manifest_for_another_product_is_rejected() {
        let error = parse_manifest(&manifest(
            "other-launcher",
            "0.2.0",
            json!("https://example.test"),
        ))
        .unwrap_err();
        assert!(matches!(error, UpdateError::WrongProduct { .. }));
    }

    #[test]
    fn the_four_outcomes_are_distinct() {
        let newer = manifest(PRODUCT, "0.2.0", json!("https://example.test/0.2.0"));
        let available = evaluate(Ok(newer), "0.1.0").unwrap();
        let UpdateOutcome::Available {
            sha256, signature, ..
        } = available
        else {
            panic!("expected Available, got {available:?}");
        };
        assert_eq!(sha256, SHA256);
        assert_eq!(signature, None);
        let same = manifest(PRODUCT, "0.1.0", json!("https://example.test/0.1.0"));
        assert!(matches!(
            evaluate(Ok(same), "0.1.0").unwrap(),
            UpdateOutcome::UpToDate { .. }
        ));
        assert!(matches!(
            evaluate(Err(FetchFailure::Network("offline".to_string())), "0.1.0").unwrap(),
            UpdateOutcome::CheckFailed { .. }
        ));
        assert!(matches!(
            evaluate(
                Err(FetchFailure::RateLimited {
                    retry_after_seconds: Some(60)
                }),
                "0.1.0"
            )
            .unwrap(),
            UpdateOutcome::RateLimited {
                retry_after_seconds: Some(60)
            }
        ));
        assert!(evaluate(Ok(b"{".to_vec()), "0.1.0").is_err());
    }
}
