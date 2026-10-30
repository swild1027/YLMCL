fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Reserve virtual stack space for WebView2/COM initialization.
        // Windows commits physical pages only as needed.
        println!("cargo:rustc-link-arg-bin=ylmcl-desktop=/STACK:8388608");
    }
    tauri_build::build();
}
