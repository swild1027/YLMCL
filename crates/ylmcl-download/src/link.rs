use reqwest::{
    header::{CONTENT_DISPOSITION, CONTENT_TYPE},
    Response,
};

pub(crate) fn is_html_response(response: &Response) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|mime| {
            mime.trim().eq_ignore_ascii_case("text/html")
                || mime.trim().eq_ignore_ascii_case("application/xhtml+xml")
        })
}

pub(crate) fn looks_like_html(prefix: &[u8]) -> bool {
    let prefix = prefix.strip_prefix(b"\xef\xbb\xbf").unwrap_or(prefix);
    let prefix = prefix.trim_ascii_start();
    [b"<!doctype html".as_slice(), b"<html", b"<head", b"<body"]
        .iter()
        .any(|tag| {
            prefix
                .get(..tag.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(tag))
                && prefix
                    .get(tag.len())
                    .is_some_and(|next| *next == b'>' || next.is_ascii_whitespace())
        })
}

pub(crate) fn suggested_name(response: &Response) -> Option<String> {
    response
        .headers()
        .get(CONTENT_DISPOSITION)
        .and_then(|value| value.to_str().ok())
        .and_then(disposition_name)
        .or_else(|| {
            response
                .url()
                .path_segments()?
                .next_back()
                .and_then(percent_decode)
        })
}

fn disposition_name(value: &str) -> Option<String> {
    let mut quoted = false;
    let mut escaped = false;
    let mut split = value.split(|c| {
        if escaped {
            escaped = false;
        } else if c == '\\' && quoted {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if c == ';' && !quoted {
            return true;
        }
        false
    });
    split.next();
    let mut plain = None;
    for parameter in split {
        let Some((key, value)) = parameter.trim().split_once('=') else {
            continue;
        };
        let value = value.trim();
        if key.trim().eq_ignore_ascii_case("filename*") {
            if let Some((charset, rest)) = value.split_once('\'') {
                if charset.eq_ignore_ascii_case("utf-8") {
                    if let Some((_, encoded)) = rest.split_once('\'') {
                        if let Some(name) = percent_decode(encoded) {
                            return Some(name);
                        }
                    }
                }
            }
        } else if key.trim().eq_ignore_ascii_case("filename") {
            plain = Some(
                value
                    .strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
                    .unwrap_or(value)
                    .to_owned(),
            );
        }
    }
    plain
}

fn percent_decode(value: &str) -> Option<String> {
    let mut bytes = value.bytes();
    let mut output = Vec::with_capacity(value.len());
    while let Some(byte) = bytes.next() {
        output.push(if byte == b'%' {
            let hi = (bytes.next()? as char).to_digit(16)? as u8;
            let lo = (bytes.next()? as char).to_digit(16)? as u8;
            (hi << 4) | lo
        } else {
            byte
        });
    }
    String::from_utf8(output)
        .ok()
        .filter(|value| !value.is_empty())
}
