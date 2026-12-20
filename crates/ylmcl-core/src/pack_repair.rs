//! Only an explicit repair may restore a missing, managed pack member.
use crate::SafeRelativePath;

pub fn eligible(name: &str) -> bool {
    let Some((parent, file)) = name.rsplit_once('/') else {
        return false;
    };
    let expected = match parent {
        "mods" => "jar",
        "resourcepacks" | "shaderpacks" => "zip",
        other
            if other
                .strip_prefix("versions/")
                .and_then(|p| p.strip_suffix("/mods"))
                .is_some_and(|v| !v.contains('/')) =>
        {
            "jar"
        }
        _ => return false,
    };
    // Most receipt members are configuration paths. Discard non-candidates
    // before building a validated path. Still validate every possible hit.
    file.rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(expected))
        && SafeRelativePath::parse(name).is_ok()
}

pub enum Observation<S> {
    ReferenceOnly,
    File(String),
    Occupied,
    Disabled,
    Missing(Option<S>),
}

pub enum Action<S> {
    ReferenceOnly,
    KeepSame,
    KeepChanged,
    KeepDisabled,
    Unavailable,
    Restore(S),
}

pub fn decide<S>(expected: &str, observed: Observation<S>) -> Action<S> {
    match observed {
        Observation::ReferenceOnly => Action::ReferenceOnly,
        Observation::File(hash) if hash == expected => Action::KeepSame,
        Observation::File(_) | Observation::Occupied => Action::KeepChanged,
        Observation::Disabled => Action::KeepDisabled,
        Observation::Missing(None) => Action::Unavailable,
        Observation::Missing(Some(source)) => Action::Restore(source),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_missing_managed_file_with_available_material_is_restored() {
        use Observation::*;
        assert!(matches!(
            decide("old", File::<()>("old".into())),
            Action::KeepSame
        ));
        assert!(matches!(
            decide("old", File::<()>("new".into())),
            Action::KeepChanged
        ));
        assert!(matches!(decide("old", Occupied::<()>), Action::KeepChanged));
        assert!(matches!(
            decide("old", Disabled::<()>),
            Action::KeepDisabled
        ));
        assert!(matches!(
            decide("old", Missing::<()>(None)),
            Action::Unavailable
        ));
        assert!(matches!(
            decide("old", Missing(Some("supplied file"))),
            Action::Restore("supplied file")
        ));
        assert!(matches!(
            decide("old", ReferenceOnly::<()>),
            Action::ReferenceOnly
        ));
        assert!(eligible("versions/private/mods/a.JAR"));
        for path in [
            "config/prefs.json",
            "saves/my-world/mods/a.jar",
            "mods/../a.jar",
            "mods/a.jar.disabled",
        ] {
            assert!(!eligible(path));
        }
    }
}
