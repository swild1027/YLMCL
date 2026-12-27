//! Clipboard policy shared by player diagnostics and both operator consoles.
use gpui_kit::{
    component::{
        WindowExt,
        button::{Button, ButtonVariants},
    },
    *,
};
use std::sync::Arc;

// Mask the entire line. Taking just the first word after Authorization,
// for instance, would copy the bearer value without its prefix.
const MASK: &str = "[已隐藏敏感参数]";
const RULES: &[(&str, &[&str])] = &[
    (
        "登录凭据与令牌",
        &[
            "accesstoken",
            "access_token",
            "refreshtoken",
            "refresh_token",
            "clienttoken",
            "client_token",
            "device_code",
            "id_token",
            "--token",
            "token=",
            "token:",
            "token\"",
            "token'",
            "authorization",
            "bearer ",
            "bearer\t",
            "--auth_session",
            "xboxlive=",
            "set-cookie",
            "cookie:",
            "cookie=",
            "session id is",
            "--session ",
            "sessionid=",
            "session_id=",
            "令牌",
            "/api/webhooks/",
        ],
    ),
    (
        "密码与密钥",
        &[
            "--password",
            "password=",
            "password\"",
            "password'",
            "password ",
            "passwd",
            "secret=",
            "secret:",
            "secret\"",
            "secret'",
            "api_key",
            "api-key",
            "apikey",
            "password:",
            "client_secret",
            "private key",
            "private_key",
            "privatekey",
            "--proxypass",
            "?key=",
            "&key=",
            "密码",
            "密钥",
        ],
    ),
    (
        "带签名的链接",
        &[
            "signature=",
            "?sig=",
            "&sig=",
            "?sign=",
            "&sign=",
            "x-amz-credential=",
            "x-goog-credential=",
        ],
    ),
    (
        "账号与启动参数",
        &[
            "--username",
            "--uuid",
            "--xuid",
            "userproperties",
            "launching with arguments",
            "--clientid",
            "--proxyuser",
            "-dhttp.proxy",
            "-dhttps.proxy",
        ],
    ),
];

#[derive(Default)]
struct Scan {
    in_key: bool,
    found: [bool; RULES.len()],
    hidden: usize,
}
impl Scan {
    fn sensitive(&mut self, line: &str) -> bool {
        let lower = line.trim_end().to_ascii_lowercase();
        let mut sensitive = self.in_key;
        if lower.contains("private key-----") {
            self.in_key = !lower.contains("-----end ");
        }
        // Allow spaces around '=' or ':' without merging unrelated words.
        let compact;
        let text = if [" =", " :", "\t=", "\t:"]
            .iter()
            .any(|sep| lower.contains(sep))
        {
            compact = lower.split_whitespace().collect::<String>();
            Some(compact.as_str())
        } else {
            None
        };
        for (found, (_, patterns)) in self.found.iter_mut().zip(RULES) {
            if patterns.iter().any(|p| {
                lower.contains(p)
                    || (p.ends_with(['=', ':']) && text.is_some_and(|s| s.contains(p)))
            }) {
                *found = true;
                sensitive = true;
            }
        }
        self.hidden += usize::from(sensitive);
        sensitive
    }
    fn summary(&self) -> String {
        let kinds = RULES
            .iter()
            .zip(self.found)
            .filter_map(|((name, _), hit)| hit.then_some(*name))
            .collect::<Vec<_>>()
            .join("、");
        format!("已隐藏 {} 行，涉及{}。", self.hidden, kinds)
    }
}

// Preserve the diagnostic size limit and collapse adjacent masked lines.
pub(crate) fn filtered(input: &str) -> String {
    let mut out = String::new();
    let mut masked = false;
    let mut scan = Scan::default();
    for raw in input.lines() {
        if out
            .len()
            .saturating_add(raw.len().max(MASK.len()))
            .saturating_add(1)
            > 65536
        {
            break;
        }
        if scan.sensitive(raw) {
            if !masked {
                out.push_str(MASK);
                out.push('\n');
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

// Keep ordinary output, line endings and long panel captures intact.
fn operator_output(input: &str) -> (String, Scan) {
    let mut scan = Scan::default();
    let mut out = String::with_capacity(input.len());
    for line in input.split_inclusive('\n') {
        if scan.sensitive(line) {
            out.push_str(MASK);
            out.push_str(&line[line.trim_end_matches(['\r', '\n']).len()..]);
        } else {
            out.push_str(line);
        }
    }
    (out, scan)
}

pub(crate) fn copy_operator(input: &str, w: &mut Window, cx: &mut App) {
    let (safe, scan) = operator_output(input);
    cx.write_to_clipboard(ClipboardItem::new_string(safe));
    if scan.hidden == 0 {
        return;
    }

    // Bind the opt-in action to this exact snapshot, even if new lines arrive.
    let original: Arc<str> = Arc::from(input);
    let summary = scan.summary();
    w.open_dialog(cx, move |d, _, cx| {
        let original = original.clone();
        d.centered()
            .w(px(456.))
            .title("已隐藏敏感内容并复制")
            .child(div().child(summary.clone()))
            .child(crate::ui::note(
                "原始日志没有改动。分享前请再检查一遍，原文可能包含可用的凭据。",
                cx,
            ))
            .child(
                crate::ui::row()
                    .justify_end()
                    .child(
                        Button::new("log-copy-done")
                            .primary()
                            .label("完成")
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("log-copy-original")
                            .outline()
                            .label("仍复制原文（含敏感信息）")
                            .on_click(move |_, w, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    original.to_string(),
                                ));
                                w.close_dialog(cx);
                            }),
                    ),
            )
    });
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

    #[test]
    fn output_keeps_ordinary_lines_and_never_echoes_values_in_the_notice() {
        let long = format!("世界就绪\r\n{}\r\n", "玩家正常".repeat(9000));
        let (copied, scan) = super::operator_output(&long);
        assert_eq!(long, copied);
        assert_eq!(scan.hidden, 0);
        let (safe, scan) = super::operator_output(
            "connected\r\napiKey = fake1\r\nhttps://local.invalid/pack?X-Amz-Signature=fake2&token=fake3\n-----BEGIN RSA PRIVATE KEY-----\nfake4\n-----END RSA PRIVATE KEY-----\nOK",
        );
        assert_eq!(scan.hidden, 5);
        assert!(safe.starts_with("connected\r\n[已隐藏敏感参数]\r\n") && safe.ends_with("\nOK"));
        assert!(!safe.contains("fake"));
        let notice = scan.summary();
        assert!(notice.contains("密钥") && notice.contains("签名") && notice.contains("令牌"));
        assert!(!notice.contains("fake") && !notice.contains("local.invalid"));
    }
}
