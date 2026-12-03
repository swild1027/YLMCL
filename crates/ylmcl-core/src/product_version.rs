//! Launcher product versions only. Keep the CLI's historical numeric abbreviations
//! (and zero-padded comparison width); do not use these rules for game or mod versions.
use std::{cmp::Ordering, fmt};
#[derive(Clone, Debug)]
pub struct ProductVersion {
    parts: Vec<u64>,
    pre: semver::Prerelease,
}
impl ProductVersion {
    pub fn parse(s: &str) -> Result<Self, String> {
        let raw = s.trim();
        let at = raw.find(['-', '+']).unwrap_or(raw.len());
        let parts = raw[..at]
            .split('.')
            .map(|v| {
                if v.is_empty()
                    || !v.bytes().all(|c| c.is_ascii_digit())
                    || (v.len() > 1 && v.starts_with('0'))
                {
                    return Err(format!("无效发行版本：{raw}"));
                }
                v.parse::<u64>().map_err(|_| format!("无效发行版本：{raw}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Delegate all pre-release/build syntax and precedence to SemVer. Build metadata
        // never participates in ordering. Numeric components beyond patch are a CLI legacy.
        let suffix = semver::Version::parse(&format!("0.0.0{}", &raw[at..]))
            .map_err(|_| format!("无效发行版本：{raw}"))?;
        Ok(Self {
            parts,
            pre: suffix.pre,
        })
    }
}
impl fmt::Display for ProductVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, n) in self.parts.iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            write!(f, "{n}")?;
        }
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre)?;
        }
        Ok(())
    }
}
impl Ord for ProductVersion {
    fn cmp(&self, b: &Self) -> Ordering {
        for i in 0..self.parts.len().max(b.parts.len()) {
            let ord = self
                .parts
                .get(i)
                .unwrap_or(&0)
                .cmp(b.parts.get(i).unwrap_or(&0));
            if ord != Ordering::Equal {
                return ord;
            }
        }
        self.pre.cmp(&b.pre)
    }
}
impl PartialOrd for ProductVersion {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}
impl PartialEq for ProductVersion {
    fn eq(&self, b: &Self) -> bool {
        self.cmp(b) == Ordering::Equal
    }
}
impl Eq for ProductVersion {}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_prerelease_and_legacy_padding_are_consistent() {
        let v = |s| ProductVersion::parse(s).unwrap();
        assert_eq!(v("1.0"), v("1.0.0+meta"));
        assert!(v("2.0.0") > v("2.0.0-rc.2"));
        assert!(v("2.0.0-beta.10") > v("2.0.0-beta.9"));
        assert!(v("1.2.3.1") > v("1.2.3"));
        for s in ["01.2.3", "1.0.0-01", "1.0.0+", "latest"] {
            assert!(ProductVersion::parse(s).is_err(), "{s}");
        }
    }
}
