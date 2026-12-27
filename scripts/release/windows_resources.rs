//! Windows file properties are generated from the version of the actual binary.
//! The launcher additionally embeds its icon as resource 1, used by GPUI.
use std::{env, fs, path::Path};

pub fn link(out: &Path, binary: &str, description: &str, icon: bool) {
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let product = if icon {
        include_str!("product-version.txt").trim()
    } else {
        version.as_str()
    };
    let numbers: [u16; 3] = ["MAJOR", "MINOR", "PATCH"].map(|key| {
        env::var(format!("CARGO_PKG_VERSION_{key}"))
            .unwrap()
            .parse::<u16>()
            .unwrap()
    });
    let pre = env::var("CARGO_PKG_VERSION_PRE").unwrap();
    let build = pre
        .rsplit('.')
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let numbers = format!("{},{},{},{}", numbers[0], numbers[1], numbers[2], build);
    let flags = if pre.is_empty() { 0 } else { 2 };
    let ico = if icon { r#"1 ICON "ylmcl.ico""# } else { "" };
    let filename = if icon && env::var_os("YLMCL_CLOSED_BETA").is_some() {
        "YLMCL"
    } else {
        binary
    };
    let rc = out.join("product.rc");
    fs::write(
        &rc,
        format!(
            r#"{ico}
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEFLAGSMASK 0x3fL
FILEFLAGS {flags}
FILEOS 0x40004L
FILETYPE 1
FILESUBTYPE 0
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "YLMCL contributors\0"
            VALUE "FileDescription", "{description}\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "InternalName", "{binary}\0"
            VALUE "OriginalFilename", "{filename}.exe\0"
            VALUE "ProductName", "YLMCL\0"
            VALUE "ProductVersion", "{product}\0"
            VALUE "LegalCopyright", "Copyright (c) YLMCL contributors\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
        ),
    )
    .unwrap();
    embed_resource::compile_for(rc, [binary], embed_resource::ParamsIncludeDirs([out]))
        .manifest_required()
        .expect("compile Windows product resources");
}
