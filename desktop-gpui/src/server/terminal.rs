//! Format trusted presentation attributes only; never interpret terminal titles,
//! clipboard sequences, links or cursor movement as native application actions.
use gpui_kit::*;
use std::{ops::Range, sync::Arc};
const ANSI: [u32; 16] = [
    0x30363d, 0xf97583, 0x86d396, 0xe6bf75, 0x80b4ff, 0xd2a8ff, 0x78d8dd, 0xd9e0e7, 0x8b949e,
    0xff9a9f, 0xa2efad, 0xffe19b, 0xa5cbff, 0xe5c5ff, 0xa0eff3, 0xf8fafc,
];
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct Ink {
    fg: Option<u32>,
    bg: Option<u32>,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
    reverse: bool,
}
fn color(i: u8) -> u32 {
    let i = u32::from(i);
    match i {
        0..16 => ANSI[i as usize],
        232.. => {
            let n = 8 + (i - 232) * 10;
            n * 0x010101
        }
        _ => {
            let n = i - 16;
            let c = |v| if v == 0 { 0 } else { 55 + v * 40 };
            (c(n / 36) << 16) | (c(n / 6 % 6) << 8) | c(n % 6)
        }
    }
}
impl Ink {
    fn apply(&mut self, s: &str) {
        if !s.bytes().all(|b| b == b';' || b.is_ascii_digit()) {
            return;
        }
        let mut it = s.split(';').map(|s| {
            if s.is_empty() {
                Some(0)
            } else {
                s.parse::<u8>().ok()
            }
        });
        while let Some(code) = it.next() {
            let Some(n) = code else { continue };
            match n {
                0 => *self = Self::default(),
                1 => self.bold = true,
                2 => self.dim = true,
                22 => {
                    self.bold = false;
                    self.dim = false
                }
                3 | 23 => self.italic = n == 3,
                4 | 24 => self.underline = n == 4,
                7 | 27 => self.reverse = n == 7,
                39 => self.fg = None,
                49 => self.bg = None,
                30..=37 => self.fg = Some(color(n - 30)),
                90..=97 => self.fg = Some(color(n - 82)),
                40..=47 => self.bg = Some(color(n - 40)),
                100..=107 => self.bg = Some(color(n - 92)),
                38 | 48 => {
                    let c = match it.next().flatten() {
                        Some(5) => it.next().flatten().map(color),
                        Some(2) => match (
                            it.next().flatten(),
                            it.next().flatten(),
                            it.next().flatten(),
                        ) {
                            (Some(r), Some(g), Some(b)) => Some(u32::from_be_bytes([0, r, g, b])),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(c) = c {
                        if n == 38 {
                            self.fg = Some(c)
                        } else {
                            self.bg = Some(c)
                        }
                    }
                }
                _ => {}
            }
        }
    }
    fn style(&self) -> HighlightStyle {
        let (fg, bg) = if self.reverse {
            (
                Some(self.bg.unwrap_or(0x101820)),
                Some(self.fg.unwrap_or(0xd9e0e7)),
            )
        } else {
            (self.fg, self.bg)
        };
        HighlightStyle {
            color: fg.map(|v| rgb(v).into()),
            background_color: bg.map(|v| rgb(v).into()),
            font_weight: self.bold.then_some(FontWeight::BOLD),
            font_style: self.italic.then_some(FontStyle::Italic),
            underline: self.underline.then_some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            fade_out: self.dim.then_some(0.35),
            ..Default::default()
        }
    }
}
#[derive(Clone)]
pub(super) struct Line {
    pub text: Arc<str>,
    pub channel: Arc<str>,
    spans: Arc<[(Range<usize>, Ink)]>,
}
impl Line {
    pub fn styled(&self) -> StyledText {
        StyledText::new(self.text.to_string())
            .with_highlights(self.spans.iter().map(|(r, i)| (r.clone(), i.style())))
    }
    pub fn parse(raw: &str, channel: String, ink: &mut Ink) -> Self {
        // The usual plain log line needs neither an intermediate String
        // nor ANSI span construction. Preserve carried colours and controls.
        if *ink == Ink::default()
            && raw.is_ascii()
            && !raw
                .as_bytes()
                .iter()
                .any(|b| b.is_ascii_control() && *b != b'\t')
        {
            return Self {
                text: Arc::from(raw),
                channel: channel.into(),
                spans: Arc::default(),
            };
        }
        let mut chars = raw.char_indices();
        let mut text = String::with_capacity(raw.len());
        let mut spans = vec![];
        let mut start = 0;
        while let Some((_, c)) = chars.next() {
            match c {
                '\x1b' => match chars.next() {
                    Some((ix, '[')) => {
                        for (end, ch) in chars.by_ref() {
                            if ('@'..='~').contains(&ch) {
                                if ch == 'm' {
                                    if start < text.len() && *ink != Ink::default() {
                                        spans.push((start..text.len(), *ink))
                                    }
                                    ink.apply(&raw[ix + 1..end]);
                                    start = text.len();
                                }
                                break;
                            }
                        }
                    }
                    Some((_, ']' | 'P' | 'X' | '^' | '_')) => {
                        let mut esc = false;
                        for (_, ch) in chars.by_ref() {
                            if ch == '\x07' || (esc && ch == '\\') {
                                break;
                            }
                            esc = ch == '\x1b'
                        }
                    }
                    _ => {}
                },
                '\t' => text.push(c),
                ch if !ch.is_control() => text.push(ch),
                _ => {}
            }
        }
        if start < text.len() && *ink != Ink::default() {
            spans.push((start..text.len(), *ink))
        }
        Self {
            text: text.into(),
            channel: channel.into(),
            spans: spans.into(),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{Ink, Line};
    #[test]
    fn colors_cross_lines_and_terminal_actions_are_not_text() {
        let mut ink = Ink::default();
        let a = Line::parse("甲\x1b[1;38;2;10;20;30m乙", "log".into(), &mut ink);
        assert_eq!(&*a.text, "甲乙");
        assert_eq!(a.spans[0].0, 3..6);
        assert_eq!(a.spans[0].1.fg, Some(0x0a141e));
        let b = Line::parse("续\x1b]52;c;untrusted\x07\x1b[0m文", "log".into(), &mut ink);
        assert_eq!(&*b.text, "续文");
        assert_eq!(b.spans[0].0, 0..3);
        assert_eq!(ink, Ink::default());
    }
}
