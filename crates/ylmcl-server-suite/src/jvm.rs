pub(crate) use ylmcl_contract::server_jvm::options;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn option_tokens_keep_windows_paths_and_quoted_values() {
        assert_eq!(
            options(r#"-Xms2G -Xmx4096m "-Dtest=C:\Server Files\pack" --add-opens java.base/java.lang=ALL-UNNAMED"#).unwrap(),
            ["-Xms2G", "-Xmx4096m", "-Dtest=C:\\Server Files\\pack", "--add-opens", "java.base/java.lang=ALL-UNNAMED"],
        );
        assert!(options(r#"-Dquote="with \"quotes\"""#).is_ok());
        assert!(options(r#"-Dquote="never closed"#).is_err());
        assert!(options("-Xms4G -Xmx1024M").is_err());
        assert!(options("-Xmx2Q").is_err());
        assert!(options("-Xmx2G -jar wrong.jar").is_err());
        assert!(options("@other.params").is_err());
    }
}
