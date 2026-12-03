//! Protected credential storage for Microsoft accounts.
//!
//! ARCH-BOUNDARY(app/credentials): owns the secret bytes only. It never talks to
//! the network and never decides whether an account still works. The first
//! Windows implementation mirrors the old C# launcher: DPAPI scoped to the
//! current user, one atomic ciphertext file per account, and an explicit
//! failure instead of a plaintext fallback.
//!
//! Wire/storage shape (schema version 1):
//! ```text
//! <auth dir>/credentials/<account id>.json
//! {"schema_version":1,"account_id":"msa-...","refresh_token":"dpapi:<base64>"}
//! ```
//! The refresh credential is the only secret persisted. Minecraft/Xbox/XSTS
//! tokens stay in memory and are re-minted from it on demand.

use std::path::{Path, PathBuf};

use ylmcl_contract::{CommandError, ErrorCode};

/// Prefix that marks a protected blob, the same convention the old launcher
/// used so the format stays recognizable.
pub(crate) const PROTECTED_PREFIX: &str = "dpapi:";

/// Schema version of one credential file.
pub(crate) const CREDENTIAL_SCHEMA_VERSION: u32 = 1;

/// Refuse to persist anything larger than this after protection; a refresh
/// token is a few hundred bytes, so a larger blob means something is wrong.
pub(crate) const MAX_PROTECTED_BYTES: usize = 16 * 1024;

#[derive(serde::Serialize, serde::Deserialize)]
struct CredentialFile {
    schema_version: u32,
    account_id: String,
    /// Protected refresh credential, `dpapi:` + base64.
    refresh_token: String,
}

/// Reads and writes one protected refresh credential per account.
#[derive(Debug, Clone)]
pub(crate) struct CredentialStore {
    dir: PathBuf,
}

impl CredentialStore {
    pub(crate) fn new(auth_dir: &Path) -> Self {
        Self {
            dir: auth_dir.join("credentials"),
        }
    }

    fn file(&self, account_id: &str) -> Result<PathBuf, CommandError> {
        let safe = sanitize_account_id(account_id).ok_or_else(|| {
            CommandError::new(
                ErrorCode::InvalidArgument,
                "account id is not a safe file name component",
            )
        })?;
        Ok(self.dir.join(format!("{safe}.json")))
    }

    /// Persist the refresh credential. A failure here is reported: the caller
    /// must not claim the account was remembered.
    pub(crate) fn save(&self, account_id: &str, refresh_token: &str) -> Result<(), CommandError> {
        if refresh_token.trim().is_empty() {
            return Err(storage_failure("the refresh credential is empty"));
        }
        let path = self.file(account_id)?;
        let protected = protect(refresh_token.as_bytes())?;
        if protected.len() > MAX_PROTECTED_BYTES {
            return Err(storage_failure(format!(
                "protected credential is {} bytes, above the {MAX_PROTECTED_BYTES}-byte limit",
                protected.len()
            )));
        }
        let document = CredentialFile {
            schema_version: CREDENTIAL_SCHEMA_VERSION,
            account_id: account_id.to_string(),
            refresh_token: format!("{PROTECTED_PREFIX}{}", base64_encode(&protected)),
        };
        let bytes = serde_json::to_vec(&document)
            .map_err(|error| storage_failure(format!("cannot encode credential: {error}")))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                storage_failure(format!(
                    "cannot create credential directory {}: {error}",
                    parent.display()
                ))
            })?;
        }
        ylmcl_storage::write_atomic_blocking(&path, &bytes).map_err(|error| {
            storage_failure(format!(
                "cannot publish credential {}: {error}",
                path.display()
            ))
        })
    }

    /// Read the refresh credential back. A missing, unreadable, tampered or
    /// foreign-user file is an explicit storage failure, never a plaintext
    /// fallback and never an empty success.
    pub(crate) fn load(&self, account_id: &str) -> Result<String, CommandError> {
        let path = self.file(account_id)?;
        let bytes = std::fs::read(&path).map_err(|error| {
            storage_failure(format!(
                "cannot read credential {}: {error}",
                path.display()
            ))
        })?;
        let document: CredentialFile = serde_json::from_slice(&bytes).map_err(|error| {
            storage_failure(format!(
                "credential file {} is not readable: {error}",
                path.display()
            ))
        })?;
        if document.schema_version != CREDENTIAL_SCHEMA_VERSION {
            return Err(storage_failure(format!(
                "credential {} uses schema {} but this build writes {}",
                path.display(),
                document.schema_version,
                CREDENTIAL_SCHEMA_VERSION
            )));
        }
        if document.account_id != account_id {
            return Err(storage_failure(format!(
                "credential {} belongs to {:?}, not {:?}",
                path.display(),
                document.account_id,
                account_id
            )));
        }
        let Some(encoded) = document.refresh_token.strip_prefix(PROTECTED_PREFIX) else {
            return Err(storage_failure(
                "credential is not in the protected dpapi: form; refusing to use plaintext",
            ));
        };
        let protected = base64_decode(encoded).map_err(|error| {
            storage_failure(format!("protected payload is not base64: {error}"))
        })?;
        if protected.len() > MAX_PROTECTED_BYTES {
            return Err(storage_failure("protected payload is above the size limit"));
        }
        let plaintext = unprotect(&protected)?;
        String::from_utf8(plaintext)
            .map_err(|_| storage_failure("unprotected credential is not valid UTF-8"))
    }

    /// Delete one credential. Missing already means signed out locally; any
    /// other failure is reported so the caller does not claim a clean removal.
    pub(crate) fn remove(&self, account_id: &str) -> Result<bool, CommandError> {
        let path = self.file(account_id)?;
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(storage_failure(format!(
                "cannot remove credential {}: {error}",
                path.display()
            ))),
        }
    }

    /// Account ids that currently have a credential file. Used by the reopen
    /// reconciliation to detect both missing and orphaned credentials.
    pub(crate) fn stored_account_ids(&self) -> Result<Vec<String>, CommandError> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(storage_failure(format!(
                    "cannot list credentials {}: {error}",
                    self.dir.display()
                )))
            }
        };
        let mut ids = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| {
                storage_failure(format!(
                    "cannot read a credential entry in {}: {error}",
                    self.dir.display()
                ))
            })?;
            if !entry
                .file_type()
                .map(|kind| kind.is_file())
                .unwrap_or(false)
            {
                continue;
            }
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                if !stem.is_empty() {
                    ids.push(stem.to_string());
                }
            }
        }
        Ok(ids)
    }
}

fn storage_failure(message: impl Into<String>) -> CommandError {
    CommandError::new(
        ErrorCode::CredentialStorageFailed,
        format!("credential storage failed: {}", message.into()),
    )
}

/// Account ids are backend-generated (`msa-<uuid>`), but the store still
/// refuses separators and relative components instead of trusting the caller.
fn sanitize_account_id(account_id: &str) -> Option<String> {
    let trimmed = account_id.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains(':')
        || trimmed.chars().any(|c| c.is_control())
    {
        return None;
    }
    Some(trimmed.to_string())
}

#[cfg(windows)]
pub(crate) fn protect(plaintext: &[u8]) -> Result<Vec<u8>, CommandError> {
    ylmcl_storage::user_secret::protect(plaintext).map_err(storage_failure)
}

#[cfg(windows)]
pub(crate) fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, CommandError> {
    ylmcl_storage::user_secret::unprotect(ciphertext).map_err(storage_failure)
}

#[cfg(not(windows))]
pub(crate) fn protect(_plaintext: &[u8]) -> Result<Vec<u8>, CommandError> {
    Err(storage_failure(
        "no protected credential store is implemented for this platform; refusing plaintext",
    ))
}

#[cfg(not(windows))]
pub(crate) fn unprotect(_ciphertext: &[u8]) -> Result<Vec<u8>, CommandError> {
    Err(storage_failure(
        "no protected credential store is implemented for this platform; refusing plaintext",
    ))
}

/// The DPAPI envelope uses standard, padded Base64; historical line wrapping
/// is accepted without changing the encrypted payload or its owner.
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
pub(crate) fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    let cleaned;
    let input = if text.bytes().any(|b| b.is_ascii_whitespace()) {
        cleaned = text
            .bytes()
            .filter(|b| !b.is_ascii_whitespace())
            .collect::<Vec<_>>();
        cleaned.as_slice()
    } else {
        text.as_bytes()
    };
    base64::engine::general_purpose::STANDARD
        .decode(input)
        .map_err(|_| "invalid padded base64".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join("credentials");
        std::fs::create_dir_all(&base).expect("test temp base");
        let dir = base.join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn base64_round_trips_and_rejects_damage() {
        for case in [
            b"".as_slice(),
            b"a".as_slice(),
            b"ab".as_slice(),
            b"abc".as_slice(),
            b"the quick brown fox".as_slice(),
            &[0u8, 255, 128, 7][..],
        ] {
            let encoded = base64_encode(case);
            assert_eq!(base64_decode(&encoded).unwrap(), case, "{encoded}");
        }
        assert!(base64_decode("abc").is_err());
        assert!(base64_decode("ab!c").is_err());
        assert!(base64_decode("a==b").is_err());
        assert!(base64_decode("====").is_err());
        assert!(base64_decode("YQ==Yg==").is_err());
        assert_eq!(base64_decode(" YQ==\r\n").unwrap(), b"a");
    }

    #[test]
    fn account_ids_with_separators_are_refused() {
        let dir = temp_dir("ids");
        let store = CredentialStore::new(&dir);
        for bad in ["", "..", "a/b", "a\\b", "C:x", "a\nb"] {
            assert!(store.save(bad, "token").is_err(), "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_credential_file_never_holds_plaintext() {
        let dir = temp_dir("plain");
        let store = CredentialStore::new(&dir);
        store.save("msa-1", "refresh-secret-value").expect("save");
        let raw = std::fs::read_to_string(dir.join("credentials/msa-1.json")).expect("file");
        assert!(!raw.contains("refresh-secret-value"), "{raw}");
        assert!(raw.contains("dpapi:"), "{raw}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn windows_dpapi_round_trips_for_the_current_user() {
        let dir = temp_dir("dpapi");
        let store = CredentialStore::new(&dir);
        store.save("msa-2", "refresh-token-ä").expect("save");
        assert_eq!(store.load("msa-2").expect("load"), "refresh-token-ä");
        assert!(store.remove("msa-2").expect("remove"));
        assert!(!store.remove("msa-2").expect("already gone"));
        assert!(store.load("msa-2").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plaintext_credential_is_not_accepted() {
        let dir = temp_dir("foreign");
        std::fs::create_dir_all(dir.join("credentials")).unwrap();
        std::fs::write(
            dir.join("credentials/msa-3.json"),
            r#"{"schema_version":1,"account_id":"msa-3","refresh_token":"plain-secret"}"#,
        )
        .unwrap();
        let store = CredentialStore::new(&dir);
        let error = store.load("msa-3").expect_err("plaintext must fail");
        assert_eq!(error.code, ErrorCode::CredentialStorageFailed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
