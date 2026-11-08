//! Version-isolation policy.
//!
//! The policy decides whether an instance keeps its writable game directory
//! (world, mods, config, logs) separate from the shared root. It is a pure
//! decision over version/component facts: "mod-capable" comes from the actual
//! component relation (a loader that can load mods), never from the presence of
//! a `mods` directory; "release" comes from the version metadata's `type`,
//! never from the version name. Libraries, assets and verified caches stay
//! shared; only the writable directories move.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::values::read_json;

/// One writable-directory rule for install, launch and managed resources.
/// The caller supplies the resolved runtime version id, never a UI label.
pub fn writable_game_dir(root: &Path, version: &str, isolated: bool) -> PathBuf {
    if isolated {
        root.join("versions")
            .join(crate::safe_name(version))
            .join("game")
    } else {
        root.to_path_buf()
    }
}

pub fn has_writable_game_data(directory: &Path) -> bool {
    [
        "mods",
        "config",
        "saves",
        "options.txt",
        "servers.dat",
        "resourcepacks",
        "shaderpacks",
    ]
    .iter()
    .any(|entry| directory.join(entry).exists())
}

/// Resolve an existing layout by looking at the selected version only.
pub fn detected_writable_game_dir(root: &Path, version_dir: &Path) -> PathBuf {
    let nested = version_dir.join("game");
    if has_writable_game_data(&nested) {
        return nested;
    }
    if has_writable_game_data(version_dir) {
        return version_dir.to_path_buf();
    }
    let metadata = read_json(&version_dir.join("YLMCL.json"))
        .or_else(|_| read_json(&version_dir.join("CraftPilot.json")))
        .ok();
    if metadata
        .as_ref()
        .and_then(|value| value.get("isolation"))
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        return nested;
    }
    root.to_path_buf()
}

/// The five supported policies. Serialized names are part of the wire contract.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsolationPolicy {
    /// Share the writable directory with the root.
    #[default]
    Off,
    /// Isolate versions whose components can load mods.
    ModCapable,
    /// Isolate versions whose metadata type is not `release`.
    NonRelease,
    /// The union of the two rules above.
    ModCapableOrNonRelease,
    /// Isolate every version.
    All,
}

impl IsolationPolicy {
    /// The stable wire/display name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::ModCapable => "mod_capable",
            Self::NonRelease => "non_release",
            Self::ModCapableOrNonRelease => "mod_capable_or_non_release",
            Self::All => "all",
        }
    }

    /// Resolve the policy against the facts this instance actually has.
    ///
    /// `release` is optional on purpose: when the metadata needed to decide is
    /// not available, a policy that depends on it must not silently treat the
    /// version as a shared vanilla one. The caller has to ask for an explicit
    /// policy instead.
    pub fn resolve(self, facts: IsolationFacts) -> Result<bool, IsolationUnknown> {
        match self {
            Self::Off => Ok(false),
            Self::All => Ok(true),
            Self::ModCapable => Ok(facts.mod_capable),
            Self::NonRelease => match facts.release {
                Some(release) => Ok(!release),
                None => Err(IsolationUnknown::VersionType),
            },
            Self::ModCapableOrNonRelease => {
                if facts.mod_capable {
                    return Ok(true);
                }
                match facts.release {
                    Some(release) => Ok(!release),
                    None => Err(IsolationUnknown::VersionType),
                }
            }
        }
    }
}

impl std::str::FromStr for IsolationPolicy {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_lowercase().replace('_', "-");
        match normalized.as_str() {
            "off" | "none" => Ok(Self::Off),
            "mod-capable" | "mods" => Ok(Self::ModCapable),
            "non-release" | "snapshot" => Ok(Self::NonRelease),
            "mod-capable-or-non-release" | "union" => Ok(Self::ModCapableOrNonRelease),
            "all" => Ok(Self::All),
            other => Err(format!(
                "isolation policy must be off, mod_capable, non_release, \
                 mod_capable_or_non_release, or all, not {other:?}"
            )),
        }
    }
}

impl std::fmt::Display for IsolationPolicy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The facts an effective isolation decision is made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsolationFacts {
    /// True when the instance has a component that can load mods. An instance
    /// with only the base game is not mod-capable.
    pub mod_capable: bool,
    /// `Some(true)` for a `release` version, `Some(false)` for any other
    /// metadata type, `None` when the metadata was not available.
    pub release: Option<bool>,
}

/// Why a policy could not decide without guessing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsolationUnknown {
    /// The policy depends on the version metadata type, which is not known yet.
    VersionType,
}

impl std::fmt::Display for IsolationUnknown {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::VersionType => formatter.write_str(
                "the isolation policy depends on the version metadata type, which is not known \
                 yet; choose an explicit instance policy or retry once the metadata is available",
            ),
        }
    }
}

impl std::error::Error for IsolationUnknown {}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(mod_capable: bool, release: Option<bool>) -> IsolationFacts {
        IsolationFacts {
            mod_capable,
            release,
        }
    }

    #[test]
    fn every_policy_decides_from_facts_not_from_directories_or_names() {
        let cases = [
            (IsolationPolicy::Off, true, Some(true), false),
            (IsolationPolicy::Off, true, Some(false), false),
            (IsolationPolicy::All, false, Some(true), true),
            (IsolationPolicy::ModCapable, true, Some(true), true),
            (IsolationPolicy::ModCapable, false, Some(true), false),
            (IsolationPolicy::ModCapable, false, Some(false), false),
            (IsolationPolicy::NonRelease, true, Some(true), false),
            (IsolationPolicy::NonRelease, false, Some(false), true),
            (
                IsolationPolicy::ModCapableOrNonRelease,
                true,
                Some(true),
                true,
            ),
            (
                IsolationPolicy::ModCapableOrNonRelease,
                false,
                Some(true),
                false,
            ),
            (
                IsolationPolicy::ModCapableOrNonRelease,
                false,
                Some(false),
                true,
            ),
        ];
        for (policy, mod_capable, release, expected) in cases {
            let actual = policy.resolve(facts(mod_capable, release)).unwrap();
            assert_eq!(
                actual, expected,
                "{policy} with mod_capable={mod_capable} release={release:?}"
            );
        }
    }

    #[test]
    fn a_policy_that_needs_the_version_type_refuses_to_guess() {
        for policy in [
            IsolationPolicy::NonRelease,
            IsolationPolicy::ModCapableOrNonRelease,
        ] {
            let error = policy.resolve(facts(false, None)).unwrap_err();
            assert_eq!(error, IsolationUnknown::VersionType);
        }
        // These do not need the type at all.
        assert!(!IsolationPolicy::Off.resolve(facts(false, None)).unwrap());
        assert!(IsolationPolicy::All.resolve(facts(false, None)).unwrap());
        assert!(IsolationPolicy::ModCapable
            .resolve(facts(true, None))
            .unwrap());
    }

    #[test]
    fn wire_names_round_trip() {
        for policy in [
            IsolationPolicy::Off,
            IsolationPolicy::ModCapable,
            IsolationPolicy::NonRelease,
            IsolationPolicy::ModCapableOrNonRelease,
            IsolationPolicy::All,
        ] {
            let encoded = serde_json::to_string(&policy).unwrap();
            assert_eq!(encoded, format!("\"{}\"", policy.as_str()));
            let parsed: IsolationPolicy = policy.as_str().parse().unwrap();
            assert_eq!(parsed, policy);
        }
        assert_eq!(
            "mod-capable-or-non-release"
                .parse::<IsolationPolicy>()
                .unwrap(),
            IsolationPolicy::ModCapableOrNonRelease
        );
        assert!("everything".parse::<IsolationPolicy>().is_err());
    }
}
