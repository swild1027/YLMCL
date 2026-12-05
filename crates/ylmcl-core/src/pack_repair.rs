//! Only an explicit repair may restore a missing, managed pack member.
use crate::SafeRelativePath;

pub fn eligible(name: &str) -> bool {
    let Ok(path) = SafeRelativePath::parse(name) else {
        return false;
    };
    let parts: Vec<_> = path.as_str().split('/').collect();
    match &parts[..] {
        ["mods", file] | ["versions", _, "mods", file] => {
            file.to_ascii_lowercase().ends_with(".jar")
        }
        ["resourcepacks" | "shaderpacks", file] => file.to_ascii_lowercase().ends_with(".zip"),
        _ => false,
    }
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
