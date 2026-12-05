// Reuse the same multicolour inventory artwork as the WebView. GPUI's
// monochrome icon masks are deliberately not used for these illustrations.
fn main() {
    const PATH: &str = "../frontend/src/assets/resource-items.svg";
    println!("cargo:rerun-if-changed={PATH}");
    let sprite = std::fs::read_to_string(PATH).expect("shared inventory artwork");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for key in ["modpack", "mod", "resourcepack"] {
        let (_, symbol) = sprite
            .split_once(&format!("<symbol id=\"{key}\""))
            .expect("missing inventory symbol");
        let (attributes, paths) = symbol.split_once('>').unwrap();
        let (paths, _) = paths.split_once("</symbol>").unwrap();
        std::fs::write(output.join(format!("{key}.svg")),format!(r#"<svg xmlns="http://www.w3.org/2000/svg" fill="none" width="96" height="96" {attributes}>{paths}</svg>"#)).unwrap();
    }
}
