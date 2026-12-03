//! Read the two metadata documents an installer jar carries.
//!
//! The installer jar is the source of truth for both its processor profile and
//! the version document it installs. Reading them from the same verified jar
//! avoids a second network fetch (and a second, potentially mismatched copy).

use serde_json::Value;

pub const INSTALL_PROFILE_ENTRY: &str = "install_profile.json";
pub const VERSION_ENTRY: &str = "version.json";

const MAX_METADATA_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallerPackage {
    pub install_profile: Value,
    pub version: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InstallerPackageError {
    #[error("installer jar is not a readable zip: {0}")]
    Zip(String),
    #[error("installer jar {entry} is not valid json: {reason}")]
    Json { entry: String, reason: String },
}

pub fn read_installer_package(bytes: &[u8]) -> Result<InstallerPackage, InstallerPackageError> {
    let install_profile =
        crate::zip::read_zip_entry(bytes, INSTALL_PROFILE_ENTRY, MAX_METADATA_BYTES)
            .map_err(InstallerPackageError::Zip)?;
    let version = crate::zip::read_zip_entry(bytes, VERSION_ENTRY, MAX_METADATA_BYTES)
        .map_err(InstallerPackageError::Zip)?;
    Ok(InstallerPackage {
        install_profile: parse_entry(INSTALL_PROFILE_ENTRY, &install_profile)?,
        version: parse_entry(VERSION_ENTRY, &version)?,
    })
}

fn parse_entry(entry: &str, bytes: &[u8]) -> Result<Value, InstallerPackageError> {
    serde_json::from_slice(bytes).map_err(|error| InstallerPackageError::Json {
        entry: entry.to_string(),
        reason: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stored (uncompressed) two-entry archive, enough to exercise the
    /// reader without a zip dependency.
    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut local = Vec::new();
        let mut central = Vec::new();
        for (name, content) in entries {
            let offset = local.len() as u32;
            // Local header: signature, version, flags, method, time, date,
            // crc, compressed size, uncompressed size, name length, extra length.
            local.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            local.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            local.extend_from_slice(&crc32fast::hash(content).to_le_bytes());
            local.extend_from_slice(&(content.len() as u32).to_le_bytes());
            local.extend_from_slice(&(content.len() as u32).to_le_bytes());
            local.extend_from_slice(&(name.len() as u16).to_le_bytes());
            local.extend_from_slice(&[0, 0]);
            local.extend_from_slice(name.as_bytes());
            local.extend_from_slice(content);

            // Central directory entry, 46 bytes before the name.
            central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&crc32fast::hash(content).to_le_bytes());
            central.extend_from_slice(&(content.len() as u32).to_le_bytes());
            central.extend_from_slice(&(content.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let directory_offset = local.len() as u32;
        let directory_size = central.len() as u32;
        let mut zip = local;
        zip.extend_from_slice(&central);
        zip.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
        zip.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        zip.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        zip.extend_from_slice(&directory_size.to_le_bytes());
        zip.extend_from_slice(&directory_offset.to_le_bytes());
        zip.extend_from_slice(&[0, 0]);
        zip
    }

    #[test]
    fn both_documents_are_read_from_the_verified_jar() {
        let zip = archive(&[
            (INSTALL_PROFILE_ENTRY, br#"{"spec":1,"minecraft":"1.20.1"}"#),
            (VERSION_ENTRY, br#"{"id":"1.20.1-forge-47.2.0"}"#),
        ]);
        let package = read_installer_package(&zip).unwrap();
        assert_eq!(package.install_profile["spec"], 1);
        assert_eq!(package.version["id"].as_str(), Some("1.20.1-forge-47.2.0"));
    }

    #[test]
    fn a_missing_document_names_the_entry() {
        let zip = archive(&[(VERSION_ENTRY, br#"{"id":"x"}"#)]);
        let error = read_installer_package(&zip).unwrap_err();
        assert!(
            matches!(&error, InstallerPackageError::Zip(message) if message.contains(INSTALL_PROFILE_ENTRY)),
            "{error}"
        );
    }

    #[test]
    fn invalid_json_is_not_accepted_as_a_profile() {
        let zip = archive(&[
            (INSTALL_PROFILE_ENTRY, b"not json"),
            (VERSION_ENTRY, br#"{"id":"x"}"#),
        ]);
        let error = read_installer_package(&zip).unwrap_err();
        assert!(
            matches!(&error, InstallerPackageError::Json { entry, .. } if entry == INSTALL_PROFILE_ENTRY),
            "{error}"
        );
    }
}
