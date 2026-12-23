#[cfg(windows)]
#[path = "../../scripts/release/windows_resources.rs"]
mod windows_resources;

fn main() {
    #[cfg(windows)]
    {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        windows_resources::link(
            &out,
            "ylmcl-session-supervisor",
            "YLMCL Game Supervisor",
            false,
        );
    }
}
