//! Opt-in startup measurement, independent of business commands and state.
use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub const READY_EVENT: &str = "ylmcl://instance-view-ready";

pub struct StartupProbe {
    output: PathBuf,
    started: Instant,
    recorded: AtomicBool,
}

impl StartupProbe {
    pub fn from_args(started: Instant) -> io::Result<Option<Self>> {
        std::env::args()
            .find_map(|arg| arg.strip_prefix("--startup-metrics=").map(PathBuf::from))
            .map(|output| Self::new(output, started))
            .transpose()
    }

    fn new(output: PathBuf, started: Instant) -> io::Result<Self> {
        if !output.is_absolute() || !output.parent().is_some_and(|p| p.is_dir()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "--startup-metrics requires an absolute new file in an existing directory",
            ));
        }
        if output.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "startup metrics file already exists",
            ));
        }
        Ok(Self {
            output,
            started,
            recorded: AtomicBool::new(false),
        })
    }

    pub fn record(&self) -> io::Result<()> {
        if self.recorded.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let elapsed_ms = self.started.elapsed().as_secs_f64() * 1000.0;
        let ready_unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_millis();
        // Never replace an existing file, including one created after argument validation.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.output)?;
        writeln!(file, "{{\"schema_version\":1,\"pid\":{},\"view\":\"instances-first-paint\",\"since_run_ms\":{elapsed_ms:.3},\"ready_unix_ms\":{ready_unix_ms}}}", std::process::id())?;
        file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostics_cannot_replace_a_file_created_after_validation() {
        let path = std::env::temp_dir().join(format!(
            "ylmcl-startup-{}-{}.json",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let probe = StartupProbe::new(path.clone(), Instant::now()).unwrap();
        std::fs::write(&path, b"existing-user-data").unwrap();
        assert_eq!(
            probe.record().unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"existing-user-data");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn relative_destination_is_rejected_without_writing() {
        assert!(StartupProbe::new(PathBuf::from("relative.json"), Instant::now()).is_err());
    }
}
