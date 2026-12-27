fn main() {
    println!("cargo:rustc-check-cfg=cfg(embedded_supervisor)");
    println!("cargo:rerun-if-env-changed=YLMCL_CLOSED_BETA");
    println!("cargo:rerun-if-env-changed=YLMCL_BETA_SUPERVISOR_PATH");
    if std::env::var("YLMCL_CLOSED_BETA").as_deref() == Ok("1") {
        let path = std::env::var("YLMCL_BETA_SUPERVISOR_PATH")
            .expect("closed playtests require the verified supervisor binary");
        assert!(std::path::Path::new(&path).is_absolute());
        println!("cargo:rerun-if-changed={path}");
        println!("cargo:rustc-cfg=embedded_supervisor");
    }
}
