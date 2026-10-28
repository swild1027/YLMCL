//! The single version identity for the Rust launcher line.
//!
//! It feeds `--version`, the HTTP user agent, and update checks. The C#
//! launcher is a separate product line with its own version space.

pub const PRODUCT: &str = "ylmcl-rust";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn user_agent() -> String {
    format!("{PRODUCT}/{VERSION}")
}

pub fn version_line() -> String {
    format!("{PRODUCT} {VERSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_constant_feeds_the_cli_and_the_user_agent() {
        assert_eq!(version_line(), format!("ylmcl-rust {VERSION}"));
        assert_eq!(user_agent(), format!("ylmcl-rust/{VERSION}"));
        assert!(!PRODUCT.is_empty());
    }
}
