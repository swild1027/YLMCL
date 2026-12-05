//! A form edits scalar source spans. Neither JSON nor YAML is serialized as
//! a whole document, so comments, key order, whitespace and unrelated values survive.
use std::{collections::HashMap, ops::Range};
use tree_sitter::{Node, Parser};
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Properties,
    Json,
    Yaml,
    Other,
}
impl Format {
    pub fn for_path(p: &str) -> Self {
        match p
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "properties" => Self::Properties,
            "json" => Self::Json,
            "yml" | "yaml" => Self::Yaml,
            _ => Self::Other,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Bool,
    Number,
    Text,
}
#[derive(Clone)]
pub(super) struct Scalar {
    pub key: String,
    pub label: String,
    pub value: String,
    pub kind: Kind,
    pub span: Range<usize>,
    prefix: bool,
}
pub(super) struct Fields {
    pub rows: Vec<Scalar>,
    pub skipped: bool,
}
pub(super) fn sensitive(s: &str) -> bool {
    let s = s.to_ascii_lowercase().replace(['-', '_', '.', ' '], "");
    [
        "password",
        "passwd",
        "secret",
        "token",
        "privatekey",
        "credential",
        "apikey",
    ]
    .iter()
    .any(|k| s.contains(k))
}
fn unescape(s: &str) -> Option<String> {
    let mut src = s.chars();
    let mut units = vec![];
    while let Some(c) = src.next() {
        let c = if c == '\\' {
            match src.next()? {
                'u' => {
                    let mut n = 0;
                    for _ in 0..4 {
                        n = n * 16 + src.next()?.to_digit(16)?;
                    }
                    units.push(n as u16);
                    continue;
                }
                't' => '\t',
                'r' => '\r',
                'n' => '\n',
                'f' => '\u{c}',
                c => c,
            }
        } else {
            c
        };
        units.extend_from_slice(c.encode_utf16(&mut [0; 2]));
    }
    String::from_utf16(&units).ok()
}
fn properties(text: &str) -> Fields {
    let mut rows = vec![];
    let mut keys = HashMap::new();
    let mut offset = 0;
    let mut skip = false;
    let mut continuing = false;
    for physical in text.split_inclusive(['\r', '\n']) {
        let line = physical.trim_end_matches(['\r', '\n']);
        let start = offset;
        offset += physical.len();
        if physical == "\n" && start > 0 && text.as_bytes()[start - 1] == b'\r' {
            continue;
        }
        let rest = line.trim_start_matches([' ', '\t', '\u{c}']);
        let continuation = line.bytes().rev().take_while(|b| *b == b'\\').count() % 2 != 0;
        if continuing {
            continuing = continuation;
            continue;
        }
        if rest.is_empty() || rest.starts_with(['#', '!']) {
            continue;
        }
        let mut end = 0;
        let mut esc = false;
        for (at, c) in rest.char_indices() {
            if !esc && matches!(c, ' ' | '\t' | '\u{c}' | ':' | '=') {
                break;
            }
            esc = c == '\\' && !esc;
            end = at + c.len_utf8();
        }
        let key = unescape(&rest[..end]);
        continuing = continuation;
        let Some(key) = key else {
            skip = true;
            continue;
        };
        if continuation {
            skip = true;
            keys.remove(&key);
            continue;
        }
        let tail = &rest[end..];
        let tail = tail.trim_start_matches([' ', '\t', '\u{c}']);
        let raw = tail
            .strip_prefix(['=', ':'])
            .unwrap_or(tail)
            .trim_start_matches([' ', '\t', '\u{c}']);
        let Some(value) = unescape(raw) else {
            keys.remove(&key);
            skip = true;
            continue;
        };
        let kind = if matches!(value.as_str(), "true" | "false") {
            Kind::Bool
        } else if value.parse::<serde_json::Number>().is_ok() {
            Kind::Number
        } else {
            Kind::Text
        };
        let i = rows.len();
        keys.insert(key.clone(), i);
        rows.push(Scalar {
            key: key.clone(),
            label: key,
            value,
            kind,
            span: start + line.len() - raw.len()..start + line.len(),
            prefix: end == rest.len(),
        });
    }
    Fields {
        rows: rows
            .into_iter()
            .enumerate()
            .filter(|(i, r)| keys.get(&r.key) == Some(i))
            .map(|(_, r)| r)
            .collect(),
        skipped: skip,
    }
}
fn scalar_node(mut n: Node<'_>) -> Option<Node<'_>> {
    loop {
        match n.kind() {
            "flow_node" | "plain_scalar" if n.named_child_count() == 1 => n = n.named_child(0)?,
            _ => return Some(n),
        }
    }
}
fn string_value(kind: &str, raw: &str) -> Option<String> {
    match kind {
        "string" | "double_quote_scalar" => serde_json::from_str::<String>(raw).ok(),
        "single_quote_scalar" => Some(
            raw.strip_prefix('\'')?
                .strip_suffix('\'')?
                .replace("''", "'"),
        ),
        "string_scalar" | "integer_scalar" | "boolean_scalar" | "float_scalar" => Some(raw.into()),
        _ => None,
    }
}
fn visit(n: Node<'_>, s: &str, path: &mut Vec<String>, out: &mut Fields, depth: usize) {
    if depth > 96 || path.len() > 48 || out.rows.len() >= 500 {
        out.skipped = true;
        return;
    }
    let raw = &s[n.byte_range()];
    match n.kind() {
        "comment" => {}
        "stream" | "document" | "object" | "block_mapping" | "flow_mapping" => {
            let mut c = n.walk();
            for ch in n.named_children(&mut c) {
                visit(ch, s, path, out, depth + 1)
            }
        }
        "block_node" | "flow_node" | "block_sequence_item" | "plain_scalar" => {
            if n.named_child_count() == 1 {
                visit(n.named_child(0).unwrap(), s, path, out, depth + 1)
            } else {
                out.skipped = true
            }
        }
        "array" | "block_sequence" | "flow_sequence" => {
            let mut c = n.walk();
            for (i, ch) in n
                .named_children(&mut c)
                .filter(|n| n.kind() != "comment")
                .enumerate()
            {
                path.push(format!("[{i}]"));
                visit(ch, s, path, out, depth + 1);
                path.pop();
            }
        }
        "pair" | "flow_pair" | "block_mapping_pair" => {
            let Some((key, val)) = n
                .child_by_field_name("key")
                .and_then(scalar_node)
                .zip(n.child_by_field_name("value"))
            else {
                out.skipped = true;
                return;
            };
            let Some(key) = string_value(key.kind(), &s[key.byte_range()]) else {
                out.skipped = true;
                return;
            };
            if key == "<<" {
                out.skipped = true;
                return;
            }
            path.push(key);
            visit(val, s, path, out, depth + 1);
            path.pop();
        }
        k => {
            if raw.contains(['\n', '\r']) || path.is_empty() {
                out.skipped = true;
                return;
            }
            let (kind, value) = match k {
                "string_scalar"
                    if matches!(
                        raw.to_ascii_lowercase().as_str(),
                        "y" | "yes" | "on" | "n" | "no" | "off"
                    ) =>
                {
                    (
                        Kind::Bool,
                        if matches!(raw.to_ascii_lowercase().as_str(), "y" | "yes" | "on") {
                            "true"
                        } else {
                            "false"
                        }
                        .into(),
                    )
                }
                "true" | "false" | "boolean_scalar" => (
                    Kind::Bool,
                    match raw.to_ascii_lowercase().as_str() {
                        "true" | "yes" | "on" => "true",
                        "false" | "no" | "off" => "false",
                        _ => {
                            out.skipped = true;
                            return;
                        }
                    }
                    .into(),
                ),
                "number" | "integer_scalar" | "float_scalar"
                    if raw.parse::<serde_json::Number>().is_ok() =>
                {
                    (Kind::Number, raw.into())
                }
                _ => {
                    let Some(v) = string_value(k, raw) else {
                        out.skipped = true;
                        return;
                    };
                    if !matches!(
                        k,
                        "string" | "string_scalar" | "single_quote_scalar" | "double_quote_scalar"
                    ) {
                        out.skipped = true;
                        return;
                    }
                    (Kind::Text, v)
                }
            };
            out.rows.push(Scalar {
                key: serde_json::to_string(path).expect("string path"),
                label: path.join(" › "),
                value,
                kind,
                span: n.byte_range(),
                prefix: false,
            });
        }
    }
}
pub(super) fn fields(s: &str, fmt: Format) -> Result<Fields, String> {
    if s.len() > 32768 {
        return Err("配置超过 32 KiB 的维护编辑上限。".into());
    }
    if fmt == Format::Properties {
        return Ok(properties(s));
    }
    let mut out = Fields {
        rows: vec![],
        skipped: false,
    };
    if fmt == Format::Other {
        out.skipped = true;
        return Ok(out);
    }
    if fmt == Format::Json {
        serde_json::from_str::<serde_json::Value>(s).map_err(|e| format!("JSON：{e}"))?;
    }
    let mut p = Parser::new();
    let language = if fmt == Format::Json {
        tree_sitter_json::LANGUAGE
    } else {
        tree_sitter_yaml::LANGUAGE
    };
    p.set_language(&language.into())
        .map_err(|e| e.to_string())?;
    let tree = p.parse(s, None).ok_or("解析未完成")?;
    if tree.root_node().has_error() {
        return Err("文档语法不完整，请在原文中修正后再保存。".into());
    }
    visit(tree.root_node(), s, &mut vec![], &mut out, 0);
    let mut seen = std::collections::HashSet::new();
    if out.rows.iter().any(|r| !seen.insert(&r.key)) {
        return Err("文档包含重复字段，无法确定要编辑的值。".into());
    }
    Ok(out)
}
pub(super) fn replace(source: &str, fmt: Format, f: &Scalar, new: &str) -> Result<String, String> {
    if f.kind == Kind::Number && new.parse::<serde_json::Number>().is_err() {
        return Err("请输入有效数值。".into());
    }
    if f.kind == Kind::Bool && !matches!(new, "true" | "false") {
        return Err("布尔值无效。".into());
    }
    let value = if f.kind != Kind::Text {
        new.to_owned()
    } else if fmt == Format::Properties {
        let mut v = String::new();
        let mut leading = true;
        for c in new.chars() {
            match c {
                '\\' => v.push_str("\\\\"),
                '\n' => v.push_str("\\n"),
                '\r' => v.push_str("\\r"),
                '\t' => v.push_str("\\t"),
                '\u{c}' => v.push_str("\\f"),
                ' ' if leading => v.push_str("\\ "),
                c => v.push(c),
            }
            leading &= c == ' ';
        }
        v
    } else {
        serde_json::to_string(new).map_err(|e| e.to_string())?
    };
    let mut out = source.to_owned();
    out.replace_range(
        f.span.clone(),
        &format!("{}{value}", if f.prefix { "=" } else { "" }),
    );
    Ok(out)
}
pub(super) fn normalized(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}
/// Reconcile textarea LF with source bytes only within the changed interval.
pub(super) fn edited(raw: &str, new: &str) -> String {
    let old = normalized(raw);
    let new = normalized(new);
    if old == new {
        return raw.into();
    }
    let pre = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    let post = old[pre..]
        .chars()
        .rev()
        .zip(new[pre..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    let mut positions = vec![0];
    let mut it = raw.bytes().enumerate().peekable();
    while let Some((mut i, b)) = it.next() {
        if b == b'\r' && it.peek().is_some_and(|(_, v)| *v == b'\n') {
            i = it.next().unwrap().0
        };
        positions.push(i + 1)
    }
    let eol = if raw.contains("\r\n") {
        "\r\n"
    } else if raw.contains('\r') && !raw.contains('\n') {
        "\r"
    } else {
        "\n"
    };
    format!(
        "{}{}{}",
        &raw[..positions[pre]],
        new[pre..new.len() - post].replace('\n', eol),
        &raw[positions[old.len() - post]..]
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editing_only_changes_the_addressed_scalar() {
        let src = "# 服主说明\r\nworlds:\r\n  - name: '森林' # 保留\n    limit: 7\r\n";
        let fs = fields(src, Format::Yaml).unwrap();
        let f = fs
            .rows
            .iter()
            .find(|f| f.label == "worlds › [0] › name")
            .unwrap();
        assert_eq!(
            replace(src, Format::Yaml, f, "山谷").unwrap(),
            src.replace("'森林'", "\"山谷\"")
        );
        assert_eq!(
            edited(src, &normalized(src).replace("limit: 7", "limit: 12")),
            src.replace("limit: 7", "limit: 12")
        );
    }
    #[test]
    fn effective_properties_and_escape_ranges() {
        let src = "motd=old\r\nmotd:   新\\u4e16界\nlarge=1\nlarge=a\\\r\n  b\n";
        let fs = fields(src, Format::Properties).unwrap();
        assert_eq!(fs.rows.len(), 1);
        assert_eq!(fs.rows[0].value, "新世界");
        assert_eq!(
            replace(src, Format::Properties, &fs.rows[0], " x\ny").unwrap(),
            src.replace("新\\u4e16界", "\\ x\\ny")
        );
    }
}
