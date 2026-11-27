//! Controlled subprocess for Java acquisition tests; this is not a JVM.
fn main() {
    let version = option_env!("YLMCL_FIXTURE_JAVA_VERSION").unwrap_or("17.0.1");
    eprintln!("java.version = {version}\njava.vendor = Fixture\nos.arch = amd64");
    let path = std::env::current_exe().unwrap();
    if let Some(home) = path.parent().and_then(std::path::Path::parent) {
        eprintln!("java.home = {}", home.display());
    }
}
