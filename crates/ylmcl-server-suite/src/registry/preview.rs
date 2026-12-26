//! Observe only the directory the operator selected. A wrapper can suggest a
//! single ordinary child, never execute a command or authorize registration.
use super::{directory, json, Digest, Path, Sha256, Value};
use crate::inspect::{filename, plain};
use serde::Deserialize;
use std::{fs::File, io::Read};

#[derive(Deserialize)]
pub(crate) struct Wrapper {
    working_directory: String,
    #[cfg(windows)]
    pub start_command: Value,
    #[cfg(not(windows))]
    #[serde(rename = "start_command")]
    _start: serde::de::IgnoredAny,
    #[serde(rename = "handler")]
    _handler: serde::de::IgnoredAny,
    pub plugin_directories: Option<Value>,
}

fn mcdr(root: &Path) -> Option<Wrapper> {
    if !plain(&root.join("permission.yml")).ok()?.is_file() {
        return None;
    }
    let path = root.join("config.yml");
    let meta = plain(&path).ok()?;
    const LIMIT: u64 = 256 * 1024;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > LIMIT as usize {
        return None;
    }
    // No log, plugin code, script, or unsanitized YAML enters a response.
    let wrapper: Wrapper = serde_yaml_ng::from_slice(&bytes).ok()?;
    // Some extractors omit empty directories, including mcdr/.
    (wrapper.plugin_directories.is_some() || plain(&root.join("mcdr")).is_ok_and(|m| m.is_dir()))
        .then_some(wrapper)
}

fn child(root: &Path, wrapper: &Wrapper) -> Option<String> {
    let dir = wrapper.working_directory.trim_end_matches(['/', '\\']);
    let dir = dir
        .strip_prefix("./")
        .or_else(|| dir.strip_prefix(".\\"))
        .unwrap_or(dir);
    if !filename(dir) || !plain(&root.join(dir)).ok()?.is_dir() {
        return None;
    }
    Some(dir.to_owned())
}

pub(crate) fn mcdr_parent(root: &Path) -> Option<Wrapper> {
    let parent = root.parent()?;
    let wrapper = mcdr(parent)?;
    let name = child(parent, &wrapper)?;
    let exact = registry_identity(&parent.join(name))? == registry_identity(root)?;
    exact.then_some(wrapper)
}

fn registry_identity(root: &Path) -> Option<String> {
    directory(root).ok().map(|(_, identity)| identity)
}

pub(crate) fn inspect_for_registration(root: &Path) -> Result<Value, String> {
    let (_pin, id) = directory(root)?;
    details(root, &id)
}

fn outer(root: &Path, facts: &Value) -> Option<Wrapper> {
    // A server and MCDR may be deliberately installed side by side.
    if facts["managed"] == true
        || facts["hasProperties"] == true
        || !facts["launchJar"].is_null()
        || !facts["worlds"].as_array().is_some_and(Vec::is_empty)
    {
        return None;
    }
    mcdr(root)
}
pub(crate) fn require_working_root(root: &Path, facts: &Value) -> Result<(), String> {
    if outer(root, facts).is_some() {
        return Err(
            "这里是 MCDR 管理目录。请保留已有备份，解除外层登记后再接入实际服务端目录。".into(),
        );
    }
    Ok(())
}

pub(super) fn details(root: &Path, id: &str) -> Result<Value, String> {
    let mut facts = crate::inspect::inspect(root)?;
    if facts["managed"] != true {
        if let Some(wrapper) = outer(root, &facts) {
            facts["mcdr"] = json!(true);
            facts["mcdrChild"] = json!(child(root, &wrapper));
        }
        if mcdr_parent(root).is_some() {
            facts["mcdrParent"] = json!(true);
        }
        if plain(&root.join("fabric-server-launcher.properties")).is_ok_and(|m| m.is_file()) {
            facts["fabricLayout"] = json!(true);
        }
    }
    // Path text alone does not bind an operator confirmation to a directory.
    let bytes = serde_json::to_vec(&(id, &facts)).map_err(|e| e.to_string())?;
    facts["registrationProof"] = json!(hex::encode(Sha256::digest(bytes)));
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{instances, register_reviewed};
    use std::fs;

    #[test]
    fn a_wrapper_is_not_a_server_and_a_directory_name_is_not_a_launch_proof() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let wrapper = temp.path().join("MCDR");
        let root = wrapper.join("server");
        fs::create_dir(&data).unwrap();
        fs::create_dir_all(wrapper.join("mcdr")).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(wrapper.join("permission.yml"), "level: 1").unwrap();
        fs::write(wrapper.join("start.bat"), "unused").unwrap();
        let write = |path: &str| {
            fs::write(wrapper.join("config.yml"),
            format!("handler: vanilla_handler\nworking_directory: '{path}'\nstart_command: private-test-string\n")).unwrap()
        };
        write("./server/");
        fs::write(
            root.join("server.properties"),
            "rcon.password=private-test-string\n",
        )
        .unwrap();
        fs::write(
            root.join("fabric-server-launcher.properties"),
            "serverJar=server.jar",
        )
        .unwrap();
        let summary = inspect_for_registration(&wrapper).unwrap();
        assert_eq!(summary["mcdrChild"], "server");
        assert!(!summary.to_string().contains("private-test-string"));
        assert!(register_reviewed(&data, &wrapper, summary["registrationProof"].as_str()).is_err());
        let server = inspect_for_registration(&root).unwrap();
        assert_eq!(server["mcdrParent"], true);
        assert_eq!(server["fabricLayout"], true);
        assert!(server["launchJar"].is_null());
        assert!(!server.to_string().contains("private-test-string"));
        fs::rename(&root, wrapper.join("original")).unwrap();
        fs::create_dir(&root).unwrap();
        for file in ["server.properties", "fabric-server-launcher.properties"] {
            fs::copy(wrapper.join("original").join(file), root.join(file)).unwrap();
        }
        assert!(register_reviewed(&data, &root, server["registrationProof"].as_str()).is_err());
        assert_eq!(instances(&data).unwrap(), json!([]));
        for manual in ["..", "../original", "/tmp", "nested/path", "C:/test"] {
            write(manual);
            let summary = inspect_for_registration(&wrapper).unwrap();
            assert_eq!(summary["mcdr"], true);
            assert!(summary["mcdrChild"].is_null());
        }
        let actual = inspect_for_registration(&root).unwrap();
        register_reviewed(&data, &root, actual["registrationProof"].as_str()).unwrap();
        assert_eq!(instances(&data).unwrap().as_array().unwrap().len(), 1);
    }
}
