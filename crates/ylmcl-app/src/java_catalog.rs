//! Parser for Eclipse Adoptium Temurin release metadata.
//!
//! The caller performs the HTTP request to
//! `/v3/assets/feature_releases/{major}/{ga|ea}` and passes the response body
//! to [`parse_releases`]. This module performs no I/O and selects only
//! Windows x64 Hotspot Eclipse JRE/JDK ZIP artifacts.
//!
use std::collections::HashSet;

use reqwest::Url;
use serde::Deserialize;
use ylmcl_contract::{CommandError, ErrorCode, JavaImageType, JavaRelease};

const ARCHITECTURE: &str = "x64";
const OS: &str = "windows";
const JVM_IMPL: &str = "hotspot";
const ZIP_SUFFIX: &str = ".zip";
const CHECKSUM_HEX_LEN: usize = 64;

#[derive(Debug, Deserialize)]
struct RawRelease {
    #[serde(default)]
    release_name: Option<String>,
    #[serde(default)]
    release_type: Option<String>,
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    version_data: Option<RawVersionData>,
    binaries: Vec<RawBinary>,
}

#[derive(Debug, Deserialize)]
struct RawVersionData {
    #[serde(default)]
    major: Option<i64>,
    #[serde(default)]
    openjdk_version: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawBinary {
    #[serde(default)]
    architecture: Option<String>,
    #[serde(default)]
    os: Option<String>,
    #[serde(default)]
    image_type: Option<String>,
    #[serde(default)]
    jvm_impl: Option<String>,
    #[serde(default)]
    package: Option<RawPackage>,
}

#[derive(Debug, Deserialize)]
struct RawPackage {
    #[serde(default)]
    checksum: Option<String>,
    #[serde(default)]
    link: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    name: Option<String>,
}

pub(crate) fn parse_releases(
    bytes: &[u8],
    major: i32,
    image_type: JavaImageType,
    allow_ea: bool,
) -> Result<Vec<JavaRelease>, CommandError> {
    let raw: Vec<RawRelease> = serde_json::from_slice(bytes).map_err(|error| {
        network_failed(format!("invalid Temurin feature_releases JSON: {error}"))
    })?;

    let mut releases = Vec::new();
    let mut seen_ids = HashSet::new();

    for release in raw {
        let matching_binaries: Vec<&RawBinary> = release
            .binaries
            .iter()
            .filter(|binary| binary_matches_channel(binary, image_type))
            .collect();

        if matching_binaries.is_empty() {
            continue;
        }

        let release_type = required_non_empty(release.release_type.as_deref(), "release_type")?;
        let source_channel = release_type.to_ascii_lowercase();

        if source_channel == "ea" && !allow_ea {
            continue;
        }
        let channel = match source_channel.as_str() {
            "ga" => "release",
            "ea" => "beta",
            _ => return Err(network_failed("unknown Temurin release type")),
        }
        .to_string();

        let version = release_version(&release)?;
        let actual_major = release_major(&release, &version)?;

        if actual_major != major {
            return Err(network_failed(format!(
                "Temurin release version {version:?} is for major {actual_major}, expected {major}"
            )));
        }

        for binary in matching_binaries {
            let package = binary.package.as_ref().ok_or_else(|| {
                network_failed(format!(
                    "Temurin {version} binary for {ARCHITECTURE}/{OS} has no package object"
                ))
            })?;

            let name = required_non_empty(package.name.as_deref(), "package.name")?;
            if !name.to_ascii_lowercase().ends_with(ZIP_SUFFIX) {
                continue;
            }

            let checksum = validate_checksum(package.checksum.as_deref())?;

            let size = package.size.ok_or_else(|| {
                network_failed(format!(
                    "Temurin {version} package {name:?} is missing required field package.size"
                ))
            })?;

            let link = required_non_empty(package.link.as_deref(), "package.link")?;
            validate_package_url(link)?;

            if !seen_ids.insert(checksum.clone()) {
                continue;
            }

            releases.push(JavaRelease {
                id: checksum.clone(),
                major,
                version: version.clone(),
                image_type,
                architecture: ARCHITECTURE.to_string(),
                os: OS.to_string(),
                release_channel: channel.clone(),
                published_at: release.timestamp.clone(),
                size,
                sha256: checksum,
                url: link.to_string(),
            });
        }
    }

    Ok(releases)
}

fn network_failed(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::NetworkFailed, message.into())
}

pub(crate) fn validate_artifact(release: &JavaRelease) -> Result<(), CommandError> {
    let checksum = validate_checksum(Some(&release.sha256))?;
    validate_package_url(&release.url)?;
    if release.id != checksum
        || release.os != OS
        || release.architecture != ARCHITECTURE
        || release.size == 0
        || !matches!(release.release_channel.as_str(), "release" | "beta")
    {
        return Err(CommandError::invalid_argument(
            "Java 工件的摘要、平台或发行类型无效。",
        ));
    }
    Ok(())
}

fn required_non_empty<'a>(value: Option<&'a str>, field: &str) -> Result<&'a str, CommandError> {
    match value {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() {
                Err(network_failed(format!(
                    "Temurin response has missing or empty required field {field}"
                )))
            } else {
                Ok(value)
            }
        }
        None => Err(network_failed(format!(
            "Temurin response has missing or empty required field {field}"
        ))),
    }
}

fn release_version(release: &RawRelease) -> Result<String, CommandError> {
    if let Some(version) = release
        .version_data
        .as_ref()
        .and_then(|data| data.openjdk_version.as_deref())
    {
        let version = version.trim();
        if !version.is_empty() {
            return Ok(version.to_string());
        }
    }

    if let Some(name) = release.release_name.as_deref() {
        let name = name.trim();
        if !name.is_empty() {
            return Ok(name.to_string());
        }
    }

    Err(network_failed(
        "Temurin release is missing both version_data.openjdk_version and release_name",
    ))
}

fn release_major(release: &RawRelease, version: &str) -> Result<i32, CommandError> {
    if let Some(raw_major) = release.version_data.as_ref().and_then(|data| data.major) {
        if raw_major < i32::MIN as i64 || raw_major > i32::MAX as i64 {
            return Err(network_failed(format!(
                "Temurin release {version:?} has out-of-range version_data.major {raw_major}"
            )));
        }
        return Ok(raw_major as i32);
    }

    leading_major(version).ok_or_else(|| {
        network_failed(format!(
            "Temurin release version {version:?} has no recognizable major version"
        ))
    })
}

fn leading_major(version: &str) -> Option<i32> {
    let digits = version.trim_start_matches(|character: char| !character.is_ascii_digit());
    let digits: String = digits
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect();

    digits.parse().ok()
}

fn binary_matches_channel(binary: &RawBinary, image_type: JavaImageType) -> bool {
    field_equals(binary.architecture.as_deref(), ARCHITECTURE)
        && field_equals(binary.os.as_deref(), OS)
        && field_equals(binary.jvm_impl.as_deref(), JVM_IMPL)
        && field_equals(binary.image_type.as_deref(), image_type_name(image_type))
}

fn field_equals(value: Option<&str>, expected: &str) -> bool {
    match value {
        Some(value) => value.trim().eq_ignore_ascii_case(expected),
        None => false,
    }
}

fn image_type_name(image_type: JavaImageType) -> &'static str {
    match image_type {
        JavaImageType::Jre => "jre",
        JavaImageType::Jdk => "jdk",
    }
}

fn validate_checksum(checksum: Option<&str>) -> Result<String, CommandError> {
    let checksum = checksum.ok_or_else(|| {
        network_failed("Temurin package is missing required field package.checksum")
    })?;

    if checksum.len() != CHECKSUM_HEX_LEN {
        return Err(network_failed(format!(
            "Temurin package checksum must be exactly {CHECKSUM_HEX_LEN} hex characters; got {} characters",
            checksum.len()
        )));
    }

    if !checksum.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(network_failed(
            "Temurin package checksum must contain only hexadecimal characters",
        ));
    }

    Ok(checksum.to_ascii_lowercase())
}

fn validate_package_url(link: &str) -> Result<(), CommandError> {
    let url = Url::parse(link).map_err(|error| {
        network_failed(format!("Temurin package link is not a valid URL: {error}"))
    })?;

    if url.scheme() != "https" {
        return Err(network_failed(format!(
            "Temurin package link must use https, got scheme {:?}",
            url.scheme()
        )));
    }

    let host = url
        .host_str()
        .ok_or_else(|| network_failed("Temurin package link has no host"))?;

    if !host.eq_ignore_ascii_case("github.com") && !host.eq_ignore_ascii_case("api.adoptium.net") {
        return Err(network_failed(format!(
            "Temurin package link host must be github.com or api.adoptium.net, got {host:?}"
        )));
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(network_failed(
            "Temurin package link must not contain a username or password",
        ));
    }

    if url.fragment().is_some() {
        return Err(network_failed(
            "Temurin package link must not contain a URL fragment",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const VALID_LINK: &str = "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.5%2B11/artifact.zip";

    fn package(name: &str, checksum: &str, link: &str, size: u64) -> Value {
        json!({
            "name": name,
            "checksum": checksum,
            "link": link,
            "size": size,
        })
    }

    fn binary(
        architecture: &str,
        os: &str,
        image_type: &str,
        jvm_impl: &str,
        package: Value,
    ) -> Value {
        json!({
            "architecture": architecture,
            "os": os,
            "image_type": image_type,
            "jvm_impl": jvm_impl,
            "package": package,
        })
    }

    fn version_data(major: i64, openjdk_version: &str) -> Value {
        json!({
            "major": major,
            "openjdk_version": openjdk_version,
            "semver": format!("{openjdk_version}.0"),
        })
    }

    fn release(
        release_name: &str,
        release_type: &str,
        timestamp: Value,
        version_data_json: Value,
        binaries: Vec<Value>,
    ) -> Value {
        json!({
            "release_name": release_name,
            "release_type": release_type,
            "timestamp": timestamp,
            "version_data": version_data_json,
            "binaries": binaries,
        })
    }

    fn parse_ok(
        bytes: &[u8],
        major: i32,
        image_type: JavaImageType,
        allow_ea: bool,
    ) -> Vec<JavaRelease> {
        match parse_releases(bytes, major, image_type, allow_ea) {
            Ok(releases) => releases,
            Err(error) => panic!("unexpected parse error: {error:?}"),
        }
    }

    fn parse_err(
        bytes: &[u8],
        major: i32,
        image_type: JavaImageType,
        allow_ea: bool,
    ) -> CommandError {
        match parse_releases(bytes, major, image_type, allow_ea) {
            Ok(releases) => panic!("expected error, got {} releases", releases.len()),
            Err(error) => error,
        }
    }

    #[test]
    fn filters_non_matching_binaries_and_ea_releases() {
        let checksum_a = "a".repeat(64);
        let checksum_b = "b".repeat(64);
        let checksum_c = "c".repeat(64);
        let checksum_d = "d".repeat(64);

        let body = json!([
            release(
                "jdk-21.0.5+11",
                "ga",
                json!("2025-01-02T03:04:05Z"),
                version_data(21, "21.0.5+11"),
                vec![
                    binary(
                        "x64",
                        "windows",
                        "jre",
                        "hotspot",
                        package(
                            "OpenJDK21U-jre_x64_windows_hotspot_21.0.5_11.zip",
                            &checksum_a,
                            VALID_LINK,
                            111,
                        ),
                    ),
                    binary(
                        "x64",
                        "windows",
                        "jdk",
                        "hotspot",
                        package(
                            "OpenJDK21U-jdk_x64_windows_hotspot_21.0.5_11.zip",
                            &checksum_d,
                            VALID_LINK,
                            444,
                        ),
                    ),
                ],
            ),
            release(
                "jdk-21.0.5+11",
                "ga",
                json!("2025-01-02T03:04:05Z"),
                version_data(21, "21.0.5+11"),
                vec![binary(
                    "aarch64",
                    "windows",
                    "jre",
                    "hotspot",
                    package(
                        "OpenJDK21U-jre_aarch64_windows_hotspot_21.0.5_11.zip",
                        &checksum_b,
                        VALID_LINK,
                        222,
                    ),
                )],
            ),
            release(
                "jdk-21.0.6+1",
                "ea",
                json!("2025-02-03T04:05:06Z"),
                version_data(21, "21.0.6+1-ea"),
                vec![binary(
                    "x64",
                    "windows",
                    "jre",
                    "hotspot",
                    package(
                        "OpenJDK21U-jre_x64_windows_hotspot_21.0.6_1.zip",
                        &checksum_c,
                        VALID_LINK,
                        333,
                    ),
                )],
            ),
        ]);

        let bytes = serde_json::to_vec(&body).expect("serialize fixture");

        let ga_only = parse_ok(&bytes, 21, JavaImageType::Jre, false);
        assert_eq!(ga_only.len(), 1);
        assert_eq!(ga_only[0].sha256, checksum_a);
        assert_eq!(ga_only[0].release_channel, "release");
        assert_eq!(ga_only[0].size, 111);

        let with_ea = parse_ok(&bytes, 21, JavaImageType::Jre, true);
        assert_eq!(with_ea.len(), 2);
        assert_eq!(with_ea[1].sha256, checksum_c);
        assert_eq!(with_ea[1].release_channel, "beta");
    }

    #[test]
    fn uses_timestamp_for_published_at_and_ignores_updated_at() {
        let checksum_a = "a".repeat(64);
        let checksum_b = "b".repeat(64);

        let mut null_timestamp_release = release(
            "jdk-21.0.5+11",
            "ga",
            json!(null),
            version_data(21, "21.0.5+11"),
            vec![binary(
                "x64",
                "windows",
                "jre",
                "hotspot",
                package("a.zip", &checksum_a, VALID_LINK, 111),
            )],
        );
        null_timestamp_release["updated_at"] = json!("2026-01-01T00:00:00Z");

        let body = json!([
            null_timestamp_release,
            release(
                "jdk-21.0.5+11",
                "ga",
                json!("2025-03-04T05:06:07Z"),
                version_data(21, "21.0.5+11"),
                vec![binary(
                    "x64",
                    "windows",
                    "jre",
                    "hotspot",
                    package("b.zip", &checksum_b, VALID_LINK, 222),
                )],
            ),
        ]);

        let bytes = serde_json::to_vec(&body).expect("serialize fixture");
        let releases = parse_ok(&bytes, 21, JavaImageType::Jre, false);

        assert_eq!(releases.len(), 2);
        assert_eq!(releases[0].published_at, None);
        assert_eq!(
            releases[1].published_at.as_deref(),
            Some("2025-03-04T05:06:07Z")
        );
    }

    #[test]
    fn rejects_invalid_checksums_and_package_urls() {
        let valid_checksum = "a".repeat(64);
        let invalid_hex = "g".repeat(64);

        let cases = [
            ("short checksum", "abc", VALID_LINK, "checksum"),
            (
                "non-hex checksum",
                invalid_hex.as_str(),
                VALID_LINK,
                "checksum",
            ),
            (
                "http link",
                valid_checksum.as_str(),
                "http://github.com/adoptium/a.zip",
                "https",
            ),
            (
                "wrong host",
                valid_checksum.as_str(),
                "https://example.com/a.zip",
                "host",
            ),
            (
                "credentials",
                valid_checksum.as_str(),
                "https://user:pass@github.com/a.zip",
                "username",
            ),
            (
                "fragment",
                valid_checksum.as_str(),
                "https://github.com/a.zip#fragment",
                "fragment",
            ),
        ];

        for (label, checksum, link, expected) in cases {
            let body = json!([release(
                "jdk-21.0.5+11",
                "ga",
                json!("2025-01-02T03:04:05Z"),
                version_data(21, "21.0.5+11"),
                vec![binary(
                    "x64",
                    "windows",
                    "jre",
                    "hotspot",
                    package("artifact.zip", checksum, link, 10),
                )],
            )]);

            let bytes = serde_json::to_vec(&body).expect("serialize fixture");
            let error = parse_err(&bytes, 21, JavaImageType::Jre, false);
            let message = format!("{error:?}");
            assert!(
                message.contains(expected),
                "{label}: expected {expected:?} in {message}"
            );
        }

        let missing_checksum = json!([release(
            "jdk-21.0.5+11",
            "ga",
            json!("2025-01-02T03:04:05Z"),
            version_data(21, "21.0.5+11"),
            vec![binary(
                "x64",
                "windows",
                "jre",
                "hotspot",
                json!({
                    "name": "missing-checksum.zip",
                    "link": VALID_LINK,
                    "size": 10,
                }),
            )],
        )]);

        let bytes = serde_json::to_vec(&missing_checksum).expect("serialize fixture");
        let error = parse_err(&bytes, 21, JavaImageType::Jre, false);
        let message = format!("{error:?}");
        assert!(message.contains("checksum"), "{message}");
    }

    #[test]
    fn deduplicates_artifacts_by_checksum_in_source_order() {
        let checksum_a = "a".repeat(64);
        let checksum_b = "b".repeat(64);
        let duplicate_checksum = checksum_a.to_ascii_uppercase();

        let body = json!([
            release(
                "jdk-21.0.5+11",
                "ga",
                json!("2025-01-02T03:04:05Z"),
                version_data(21, "21.0.5+11"),
                vec![
                    binary(
                        "x64",
                        "windows",
                        "jre",
                        "hotspot",
                        package("a.zip", &checksum_a, VALID_LINK, 111),
                    ),
                    binary(
                        "x64",
                        "windows",
                        "jre",
                        "hotspot",
                        package("b.zip", &checksum_b, VALID_LINK, 222),
                    ),
                ],
            ),
            release(
                "jdk-21.0.5+11",
                "ga",
                json!("2025-01-02T03:04:05Z"),
                version_data(21, "21.0.5+11"),
                vec![binary(
                    "x64",
                    "windows",
                    "jre",
                    "hotspot",
                    package("a-duplicate.zip", &duplicate_checksum, VALID_LINK, 999,),
                )],
            ),
        ]);

        let bytes = serde_json::to_vec(&body).expect("serialize fixture");
        let releases = parse_ok(&bytes, 21, JavaImageType::Jre, false);

        assert_eq!(releases.len(), 2);
        assert_eq!(releases[0].id, checksum_a);
        assert_eq!(releases[0].sha256, checksum_a);
        assert_eq!(releases[0].size, 111);
        assert_eq!(releases[1].id, checksum_b);
        assert_eq!(releases[1].size, 222);
    }
}
