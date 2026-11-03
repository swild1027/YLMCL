//! Opt-in isolation for legacy global hooks in the launcher host only.
//! This is not an overlay DLL denylist, an administrator requirement, or an
//! exception handler: an access violation cannot safely be caught and ignored.
//! Legacy IMEs/AppInit/LSP extensions are affected too; keep this explicit.
use std::io;

#[derive(Debug, PartialEq, Eq)]
enum Mode {
    Standard,
    Isolated,
}

fn mode(args: impl IntoIterator<Item = String>) -> io::Result<Mode> {
    let mut selected = None;
    for arg in args {
        if let Some(value) = arg.strip_prefix("--host-compatibility=") {
            if selected.is_some() {
                return Err(io::Error::other("duplicate --host-compatibility option"));
            }
            selected = Some(match value {
                "standard" => Mode::Standard,
                "isolated" => Mode::Isolated,
                _ => {
                    return Err(io::Error::other(
                        "--host-compatibility must be standard or isolated",
                    ))
                }
            });
        }
    }
    Ok(selected.unwrap_or(Mode::Standard))
}

/// Apply before Tauri, COM and window creation. Never writes system settings.
pub fn configure(args: impl IntoIterator<Item = String>) -> io::Result<()> {
    match mode(args)? {
        Mode::Standard => Ok(()),
        Mode::Isolated => isolate(),
    }
}

#[cfg(windows)]
fn isolate() -> io::Result<()> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetProcessMitigationPolicy(policy: i32, buffer: *const c_void, size: usize) -> i32;
        fn GetProcessMitigationPolicy(
            process: *mut c_void,
            policy: i32,
            buffer: *mut c_void,
            size: usize,
        ) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
    }
    const EXTENSION_POINT_DISABLE: i32 = 6;
    let flags: u32 = 1;
    let mut actual: u32 = 0;
    // SAFETY: both buffers are the documented four-byte policy structure.
    // The pseudo-handle refers to this host, not a game or another application.
    unsafe {
        if SetProcessMitigationPolicy(EXTENSION_POINT_DISABLE, (&flags as *const u32).cast(), 4)
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        if GetProcessMitigationPolicy(
            GetCurrentProcess(),
            EXTENSION_POINT_DISABLE,
            (&mut actual as *mut u32).cast(),
            4,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    if actual & 1 == 0 {
        return Err(io::Error::other(
            "host extension-point isolation was not applied",
        ));
    }
    eprintln!("host compatibility: isolated (legacy extension points disabled)");
    Ok(())
}

#[cfg(not(windows))]
fn isolate() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "isolated host mode requires Windows",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(args: &[&str]) -> io::Result<Mode> {
        mode(args.iter().map(|s| s.to_string()))
    }
    #[test]
    fn default_and_explicit_standard_do_not_change_policy() {
        assert_eq!(parse(&["--data-dir=C:/test"]).unwrap(), Mode::Standard);
        assert_eq!(
            parse(&["--host-compatibility=standard"]).unwrap(),
            Mode::Standard
        );
    }
    #[test]
    fn isolation_requires_explicit_selection() {
        assert_eq!(
            parse(&["--host-compatibility=isolated"]).unwrap(),
            Mode::Isolated
        );
        assert!(parse(&["--host-compatibility=typo"]).is_err());
        assert!(parse(&[
            "--host-compatibility=isolated",
            "--host-compatibility=standard"
        ])
        .is_err());
    }
}
