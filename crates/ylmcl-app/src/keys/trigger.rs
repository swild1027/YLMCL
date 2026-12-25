//! How target hotkey settings affect the transfer preview.
use super::File;

#[derive(Clone, Copy, PartialEq)]
enum Context {
    InGame,
    Gui,
}
#[derive(Clone, Copy, PartialEq)]
enum Activation {
    Press,
    Release,
}

// These are the TARGET's rules. MaLiLib can omit unchanged settings. We
// cannot infer a mod's defaults from a missing object or an unknown value.
#[derive(Clone, Copy)]
pub(super) struct Trigger {
    context: Option<Context>,
    activation: Option<Activation>,
    ordered: bool,
    strict: bool,
    pub(super) empty: Option<bool>,
}
impl Trigger {
    pub(super) fn read(file: File, rules: Option<&serde_json::Value>) -> Self {
        let get = |key: &str| rules.and_then(|v| v.get(key));
        let flag = |key| get(key).and_then(serde_json::Value::as_bool);
        let name = |key| {
            get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
        };
        let context = name("context");
        let activation = name("activate_on");
        Self {
            context: if context.eq_ignore_ascii_case("INGAME") {
                Some(Context::InGame)
            } else if context.eq_ignore_ascii_case("GUI") {
                Some(Context::Gui)
            } else {
                None
            },
            activation: if activation.eq_ignore_ascii_case("PRESS") {
                Some(Activation::Press)
            } else if activation.eq_ignore_ascii_case("RELEASE") {
                Some(Activation::Release)
            } else {
                None
            },
            ordered: flag("order_sensitive") == Some(true),
            strict: flag("allow_extra_keys") == Some(false),
            empty: if file == File::Options {
                Some(false)
            } else {
                flag("allow_empty")
            },
        }
    }
    pub(super) fn separate(self, other: Self) -> bool {
        self.context.zip(other.context).is_some_and(|(a, b)| a != b)
            || self
                .activation
                .zip(other.activation)
                .is_some_and(|(a, b)| a != b)
    }

    // The input has already been normalized to <= 8 distinct physical keys.
    // A strict short chord can fire before the longer chord is complete.
    // Never sort the keys that will be written to disk.
    pub(super) fn overlaps(self, a: &str, other: Self, b: &str) -> bool {
        let a_len = a.split(',').count();
        let b_len = b.split(',').count();
        let (short, s, long, l) = if a_len <= b_len {
            (a, self, b, other)
        } else {
            (b, other, a, self)
        };
        let prefix_len = a_len.min(b_len);
        if s.ordered && l.ordered {
            // Ordered chords have to be contiguous. Match whole key names.
            let last = if s.strict { 0 } else { a_len.abs_diff(b_len) };
            return (0..=last).any(|i| {
                short
                    .split(',')
                    .eq(long.split(',').skip(i).take(prefix_len))
            });
        }
        let width = if s.strict && l.ordered {
            prefix_len
        } else {
            usize::MAX
        };
        short
            .split(',')
            .all(|key| long.split(',').take(width).any(|v| v == key))
    }
}
