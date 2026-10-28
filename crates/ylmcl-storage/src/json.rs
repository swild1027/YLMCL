use std::marker::PhantomData;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::fs;

use crate::atomic::{absolute_path, io_error, AtomicFile};
use crate::checksum::Integrity;
use crate::error::StorageError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JsonState {
    Open,
    Committed,
    RolledBack,
}

/// A single-document JSON transaction.
///
/// The previous bytes stay in memory so a successful commit can be rolled back
/// without touching the filesystem twice. The document itself is replaced with
/// the same same-directory temp + rename rule as every other atomic write.
pub struct JsonTransaction<T> {
    path: PathBuf,
    original: Option<Vec<u8>>,
    staged: Option<Vec<u8>>,
    state: JsonState,
    marker: PhantomData<T>,
}

impl<T: Serialize + DeserializeOwned> JsonTransaction<T> {
    pub async fn begin(path: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let path = absolute_path(&path.into())?;
        let original = match fs::read(&path).await {
            Ok(bytes) => Some(bytes),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => None,
            Err(source) => return Err(io_error("read_json", &path, source)),
        };

        if let Some(bytes) = original.as_deref() {
            serde_json::from_slice::<T>(bytes).map_err(|source| StorageError::Json {
                path: path.clone(),
                source,
            })?;
        }

        Ok(Self {
            path,
            original,
            staged: None,
            state: JsonState::Open,
            marker: PhantomData,
        })
    }

    pub fn stage(&mut self, value: &T) -> Result<(), StorageError> {
        if self.state != JsonState::Open {
            return Err(StorageError::TransactionState {
                id: self.path.display().to_string(),
                state: state_name(self.state),
                expected: "open",
            });
        }
        let bytes = serde_json::to_vec_pretty(value).map_err(|source| StorageError::Json {
            path: self.path.clone(),
            source,
        })?;
        self.staged = Some(bytes);
        Ok(())
    }

    pub async fn commit(&mut self) -> Result<(), StorageError> {
        if self.state != JsonState::Open {
            return Err(StorageError::TransactionState {
                id: self.path.display().to_string(),
                state: state_name(self.state),
                expected: "open",
            });
        }
        let bytes = self
            .staged
            .clone()
            .ok_or_else(|| StorageError::TransactionState {
                id: self.path.display().to_string(),
                state: "open",
                expected: "staged",
            })?;

        let mut file = AtomicFile::create(&self.path, Integrity::None).await?;
        file.write_all(&bytes).await?;
        file.commit().await?;
        self.state = JsonState::Committed;
        Ok(())
    }

    pub async fn rollback(&mut self) -> Result<(), StorageError> {
        match self.state {
            JsonState::Open => {
                self.state = JsonState::RolledBack;
                Ok(())
            }
            JsonState::RolledBack => Ok(()),
            JsonState::Committed => {
                match self.original.clone() {
                    Some(bytes) => {
                        let mut file = AtomicFile::create(&self.path, Integrity::None).await?;
                        file.write_all(&bytes).await?;
                        file.commit().await?;
                    }
                    None => match fs::remove_file(&self.path).await {
                        Ok(()) => {}
                        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {}
                        Err(source) => {
                            return Err(io_error("remove_json", &self.path, source));
                        }
                    },
                }
                self.state = JsonState::RolledBack;
                Ok(())
            }
        }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl<T> std::fmt::Debug for JsonTransaction<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("JsonTransaction")
            .field("path", &self.path)
            .field("state", &state_name(self.state))
            .finish()
    }
}

fn state_name(state: JsonState) -> &'static str {
    match state {
        JsonState::Open => "open",
        JsonState::Committed => "committed",
        JsonState::RolledBack => "rolled_back",
    }
}
