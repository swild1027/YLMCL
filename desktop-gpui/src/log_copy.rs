//! Shared clipboard policy for crash prompts, Java errors and the diagnostics screen.
// Remove whole credential-bearing lines. Redacting only the first word after
// Authorization, for example, leaves the actual bearer value in the clipboard.
pub(crate) fn filtered(input: &str) -> String {
    let mut out = String::new();
    let mut masked = false;
    for raw in input.lines() {
        if out.len().saturating_add(raw.len()).saturating_add(1) > 65536 {
            break;
        }
        let lower = raw.to_ascii_lowercase();
        if [
            "accesstoken",
            "access_token",
            "refreshtoken",
            "refresh_token",
            "clienttoken",
            "client_token",
            "device_code",
            "id_token",
            "x-amz-signature=",
            "x-goog-signature=",
            "?sig=",
            "&sig=",
            "--token",
            "token=",
            "token:",
            "token\"",
            "authorization",
            "bearer ",
            "--auth_session",
            "--password",
            "password=",
            "password\"",
            "password ",
            "passwd",
            "secret=",
            "xboxlive=",
            "api_key",
            "apikey",
            "password:",
            "x-api-key",
            "client_secret",
            "set-cookie",
            "cookie:",
            "--username",
            "--uuid",
            "--xuid",
            "userproperties",
            "launching with arguments",
            "session id is",
            "--clientid",
            "--userproperties",
            "--proxypass",
            "--proxyuser",
            "private key",
            "--session ",
            "-dhttp.proxy",
            "-dhttps.proxy",
        ]
        .iter()
        .any(|k| lower.contains(k))
        {
            if !masked {
                out.push_str("[已隐藏敏感参数]\n");
            }
            masked = true;
            continue;
        }
        masked = false;
        out.push_str(raw);
        out.push('\n');
    }
    out.truncate(out.trim_end().len());
    out
}

#[cfg(test)]
mod tests {
    use super::filtered;
    #[test]
    fn export_hides_credential_lines_and_keeps_the_cause() {
        let input = "--accessToken bad1
Authorization: Bearer bad2
password=bad3
{\"refresh_token\":\"bad4\"}
java.lang.IllegalArgumentException: unexpected token on line 4
\tat mod.Main";
        let copied = filtered(input);
        assert!(!copied.contains("bad"));
        assert!(copied.contains("unexpected token") && copied.contains("mod.Main"));
    }
    #[test]
    fn filter_caps_whole_lines_and_skips_signed_links() {
        let text = format!(
            "reason\nclientToken=hidden\nhttps://local.invalid/test?sig=hidden\n{}",
            "省".repeat(90000)
        );
        let copied = filtered(&text);
        assert!(!copied.contains("hidden") && copied.len() <= 65536 && copied.contains("reason"));
    }
}
