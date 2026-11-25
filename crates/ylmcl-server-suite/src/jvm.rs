/// Tokenize the editable JVM option list. Quote characters group a token.
/// Backslashes stay literal except when escaping the enclosing quote.
pub(crate) fn options(source: &str) -> Result<Vec<String>, String> {
    if source.len() > 8192
        || source
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err("JVM 参数过长或含无效控制字符".into());
    }
    let mut remaining = source.chars().peekable();
    let mut tokens = Vec::new();
    while let Some(first) = remaining.next() {
        if first.is_ascii_whitespace() {
            continue;
        }
        let mut token = String::new();
        let mut quote = None;
        let mut next = Some(first);
        while let Some(c) = next {
            match quote {
                Some(q) if c == q => quote = None,
                Some(q) if c == '\\' && remaining.peek() == Some(&q) => {
                    token.push(remaining.next().unwrap());
                }
                None if matches!(c, '\'' | '"') => quote = Some(c),
                None if c.is_ascii_whitespace() => break,
                _ => token.push(c),
            }
            next = remaining.next();
        }
        if quote.is_some() {
            return Err("JVM 参数的引号未闭合".into());
        }
        tokens.push(token);
    }
    let mut value_expected = false;
    let mut min = None;
    let mut max = None;
    for token in &tokens {
        if value_expected && !token.is_empty() && !token.starts_with(['-', '@']) {
            value_expected = false;
            continue;
        }
        if value_expected
            || !token.starts_with('-')
            || token == "--"
            || matches!(
                token.split('=').next().unwrap_or(""),
                "-jar"
                    | "-m"
                    | "--module"
                    | "--source"
                    | "-version"
                    | "--version"
                    | "-help"
                    | "--help"
                    | "-?"
                    | "-X"
            )
        {
            return Err("这里只接受 JVM 参数，核心 JAR、主类和启动参数文件由服务端配置决定".into());
        }
        value_expected = matches!(
            token.as_str(),
            "--add-opens"
                | "--add-exports"
                | "--add-reads"
                | "--add-modules"
                | "--limit-modules"
                | "--patch-module"
                | "--module-path"
                | "-p"
                | "--upgrade-module-path"
                | "-cp"
                | "-classpath"
                | "--class-path"
                | "--enable-native-access"
        );
        if let Some(size) = token.strip_prefix("-Xms") {
            min = Some(heap_bytes(size)?);
        } else if let Some(size) = token.strip_prefix("-Xmx") {
            max = Some(heap_bytes(size)?);
        }
    }
    if value_expected {
        return Err("JVM 参数缺少选项值".into());
    }
    if matches!((min, max), (Some(min), Some(max)) if min > max) {
        return Err("初始堆内存 -Xms 不能大于最大堆内存 -Xmx".into());
    }
    Ok(tokens)
}

fn heap_bytes(size: &str) -> Result<u64, String> {
    let digits = size.bytes().take_while(u8::is_ascii_digit).count();
    let multiplier = match size[digits..].to_ascii_lowercase().as_str() {
        "" => 1,
        "k" => 1024,
        "m" => 1024 * 1024,
        "g" => 1024 * 1024 * 1024,
        "t" => 1024_u64.pow(4),
        _ => 0,
    };
    size[..digits]
        .parse::<u64>()
        .ok()
        .and_then(|value| value.checked_mul(multiplier))
        .filter(|value| *value > 0)
        .ok_or_else(|| "无效的 -Xms 或 -Xmx 内存值".into())
}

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
