use std::collections::BTreeMap;

fn unescape(raw: &str) -> Result<String, String> {
    let mut chars = raw.chars();
    let mut units = Vec::with_capacity(raw.len());
    while let Some(c) = chars.next() {
        let c = if c == '\\' {
            match chars.next() {
                Some('u') => {
                    let mut value = 0u16;
                    for _ in 0..4 {
                        let digit = chars
                            .next()
                            .and_then(|c| c.to_digit(16))
                            .ok_or("配置含无效的 Unicode 转义")?;
                        value = value * 16 + digit as u16;
                    }
                    units.push(value);
                    continue;
                }
                Some('r') => '\r',
                Some('n') => '\n',
                Some('t') => '\t',
                Some('f') => '\x0c',
                Some(c) => c,
                None => break,
            }
        } else {
            c
        };
        units.extend_from_slice(c.encode_utf16(&mut [0; 2]));
    }
    String::from_utf16(&units).map_err(|_| "配置中有不完整的 Unicode 字符".into())
}
fn space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\x0c')
}

// Decode just the named facts, following java.util.Properties separators, continuations and last-key wins.
pub(crate) fn select(source: &str, keys: &[&str]) -> Result<BTreeMap<String, String>, String> {
    let mut facts = BTreeMap::new();
    let mut logical = String::new();
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut physical = normalized.split('\n').peekable();
    while let Some(line) = physical.next() {
        let line = line.trim_start_matches(space);
        if logical.is_empty() && (line.is_empty() || line.starts_with(['#', '!'])) {
            continue;
        }
        logical.push_str(line);
        if logical.bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1 {
            logical.pop();
            if physical.peek().is_some() {
                continue;
            }
        }
        let mut escaped = false;
        let mut end = logical.len();
        for (index, c) in logical.char_indices() {
            if !escaped && (space(c) || matches!(c, ':' | '=')) {
                end = index;
                break;
            }
            escaped = !escaped && c == '\\';
        }
        let name = unescape(&logical[..end])?;
        if keys.contains(&name.as_str()) {
            let rest = logical[end..].trim_start_matches(space);
            let value = rest
                .strip_prefix([':', '='])
                .unwrap_or(rest)
                .trim_start_matches(space);
            facts.insert(name, unescape(value)?);
        }
        logical.clear();
    }
    Ok(facts)
}
#[cfg(test)]
mod tests {
    #[test]
    fn effective_values_match_java_continuations_and_escaped_keys() {
        let source="server-ip=127.0.0.1\r\n#server-port=1\r\nserver-port: 25000\r\nserver\\u002dip  0.0.\\\r\n  0.0\r\nmotd=x\\\r\nserver-port=9\r\n";
        let r = super::select(source, &["server-ip", "server-port"]).unwrap();
        assert_eq!(r["server-ip"], "0.0.0.0");
        assert_eq!(r["server-port"], "25000");
    }
}
