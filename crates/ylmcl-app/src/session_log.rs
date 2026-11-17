use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::SystemTime;

use same_file::Handle;

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const CHUNK_BYTES: usize = 64 * 1024;
const FLAGS: [&[u8]; 3] = [b"--accessToken", b"--access_token", b"--auth_session"];

/// State belongs to one supervised JVM. The append-only child file remains
/// usable after launcher exit, so redaction preserves the file and offsets.
pub(crate) struct SessionLog {
    path: PathBuf,
    secrets: Vec<String>,
    overlap: usize,
    identity: Option<Handle>,
    modified: Option<SystemTime>,
    offset: u64,
    flags: FlagCursor,
    original: Vec<u8>,
    masked: Vec<u8>,
}

impl SessionLog {
    pub(crate) fn new(path: PathBuf, secrets: Vec<String>) -> Self {
        let overlap = secrets
            .iter()
            .map(String::len)
            .max()
            .unwrap_or(0)
            .saturating_sub(1);
        Self {
            path,
            secrets,
            overlap,
            identity: None,
            modified: None,
            offset: 0,
            flags: FlagCursor::default(),
            original: Vec::new(),
            masked: Vec::new(),
        }
    }

    pub(crate) fn maintain(&mut self) -> io::Result<()> {
        let result = self.update();
        if result.is_err() {
            self.identity = None;
        }
        result
    }

    fn update(&mut self) -> io::Result<()> {
        let mut file = OpenOptions::new().read(true).write(true).open(&self.path)?;
        let identity = Handle::from_file(file.try_clone()?)?;
        let metadata = file.metadata()?;
        let mut length = metadata.len();
        let modified = metadata.modified().ok();
        let replaced = self.identity.as_ref() != Some(&identity);
        if !replaced && length == self.offset && modified == self.modified {
            return Ok(());
        }
        if length > MAX_BYTES {
            file.set_len(0)?;
            let message = b"[launcher: older session output truncated at 8 MiB]\n";
            file.write_all(message)?;
            length = file.metadata()?.len().min(MAX_BYTES);
            self.reset();
        } else if replaced || length <= self.offset {
            self.reset();
        }
        self.identity = Some(identity);
        self.redact_to(&mut file, length)?;
        self.modified = file.metadata()?.modified().ok();
        Ok(())
    }

    fn reset(&mut self) {
        self.offset = 0;
        self.flags = FlagCursor::default();
        self.original.clear();
        self.masked.clear();
    }

    fn redact_to(&mut self, file: &mut File, length: u64) -> io::Result<()> {
        while self.offset < length {
            let prefix = self.original.len();
            let wanted = (length - self.offset).min(CHUNK_BYTES as u64) as usize;
            file.seek(SeekFrom::Start(self.offset))?;
            self.original.resize(prefix + wanted, 0);
            let read = file.read(&mut self.original[prefix..])?;
            self.original.truncate(prefix + read);
            if read == 0 {
                break;
            }
            self.masked.extend_from_slice(&self.original[prefix..]);
            let mut changed = self.flags.mask(&mut self.masked[prefix..]);
            for secret in self.secrets.iter().filter(|secret| secret.len() >= 8) {
                for (index, window) in self.original.windows(secret.len()).enumerate() {
                    if window == secret.as_bytes() {
                        let target = &mut self.masked[index..index + secret.len()];
                        changed |= target.iter().any(|byte| *byte != b'*');
                        target.fill(b'*');
                    }
                }
            }
            if changed {
                file.seek(SeekFrom::Start(self.offset - prefix as u64))?;
                file.write_all(&self.masked)?;
            }
            self.offset += read as u64;
            let discard = self.original.len().saturating_sub(self.overlap);
            self.original.drain(..discard);
            self.masked.drain(..discard);
        }
        Ok(())
    }
}

#[derive(Default)]
struct FlagCursor {
    matched: usize,
    possible: u8,
    // Some(false) skips separators, Some(true) is inside the value.
    value: Option<bool>,
}

impl FlagCursor {
    fn mask(&mut self, bytes: &mut [u8]) -> bool {
        let mut changed = false;
        for byte in bytes {
            if let Some(started) = self.value {
                if !started && matches!(*byte, b' ' | b'\t' | b'=' | b'"') {
                    continue;
                }
                if matches!(*byte, b' ' | b'\t' | b'\r' | b'\n' | b',' | b'"') {
                    self.value = None;
                } else {
                    changed |= *byte != b'*';
                    *byte = b'*';
                    self.value = Some(true);
                }
                continue;
            }
            if self.matched == 0 && *byte != b'-' {
                continue;
            }
            let mut remaining = 0;
            for (index, flag) in FLAGS.iter().enumerate() {
                let bit = 1 << index;
                if (self.matched == 0 || self.possible & bit != 0)
                    && flag.get(self.matched) == Some(byte)
                {
                    if self.matched + 1 == flag.len() {
                        self.value = Some(false);
                        self.matched = 0;
                        break;
                    }
                    remaining |= bit;
                }
            }
            if remaining != 0 {
                self.matched += 1;
                self.possible = remaining;
            } else if self.value.is_none() {
                // Only a trailing hyphen can start a second candidate.
                self.matched = if *byte != b'-' {
                    0
                } else if self.matched == 2 {
                    2
                } else {
                    1
                };
                self.possible = 0b111;
            }
        }
        changed
    }
}

pub(crate) fn redact_for_display(bytes: &[u8]) -> String {
    let mut bytes = bytes.to_vec();
    FlagCursor::default().mask(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_logs_read_no_body_and_appends_redact_cross_boundary_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.log");
        std::fs::write(&path, b"MC-SEC").unwrap();
        let mut log = SessionLog::new(path.clone(), vec!["MC-SECRET".into()]);
        let mut append = OpenOptions::new().append(true).open(&path).unwrap();
        log.maintain().unwrap();
        log.maintain().unwrap();
        assert_eq!(log.offset, 6);
        append.write_all(b"RET ---accessTo").unwrap();
        log.maintain().unwrap();
        append.write_all(b"ken= \"other").unwrap();
        log.maintain().unwrap();
        append.write_all(b"-secret\" done\n").unwrap();
        log.maintain().unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"********* ---accessToken= \"************\" done\n"
        );
        assert!(log.original.capacity() < 2 * CHUNK_BYTES);
    }

    #[test]
    fn replacement_and_truncation_start_a_new_cursor() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.log");
        std::fs::write(&path, b"ordinary output").unwrap();
        let mut log = SessionLog::new(path.clone(), vec!["MC-SECRET".into()]);
        log.maintain().unwrap();
        std::fs::rename(&path, dir.path().join("previous.log")).unwrap();
        std::fs::write(&path, b"MC-SECRET later").unwrap();
        log.maintain().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"********* later");
        let mut append = OpenOptions::new().append(true).open(&path).unwrap();
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        log.maintain().unwrap();
        append.write_all(b"--auth_session key").unwrap();
        log.maintain().unwrap();
        let data = std::fs::read_to_string(&path).unwrap();
        assert!(data.len() < 1024 && data.ends_with("--auth_session ***"));
    }

    #[test]
    fn display_masks_flag_echoes_without_resizing() {
        let original = b"log --accessToken OTHER-SECRET, done\n";
        assert_eq!(
            redact_for_display(original),
            "log --accessToken ************, done\n"
        );
    }
}
