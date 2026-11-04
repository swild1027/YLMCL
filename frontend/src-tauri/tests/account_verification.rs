use ylmcl_desktop::accounts::official_verification_uri;

#[test]
fn only_exact_official_microsoft_device_pages_are_accepted() {
    for uri in [
        "https://www.microsoft.com/link",
        "https://microsoft.com/link",
        "https://www.microsoft.com/devicelogin",
        "https://microsoft.com/devicelogin",
    ] {
        assert_eq!(official_verification_uri(uri).unwrap(), uri);
    }
}

#[test]
fn arbitrary_credentials_and_lookalike_verification_pages_are_rejected() {
    for uri in [
        "http://www.microsoft.com/link",
        "https://example.com/link",
        "https://user:pass@www.microsoft.com/link",
        "https://www.microsoft.com.evil.example/link",
        "https://www.microsoft.com/link?next=https://example.com",
        "javascript:alert(1)",
        "",
    ] {
        assert!(official_verification_uri(uri).is_err(), "accepted {uri}");
    }
}
