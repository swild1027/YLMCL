//! Optional standard password wrappers for the existing vault master key.
//! Passwords and clear master keys never leave memory. The normal DPAPI path
//! and the restic key directory are two independent ways to unlock the vault.
use super::{ensure, err, inspect, local_repository, lock, repo_at, valid_id, vault, Result};
use rustic_core::{
    repofile::{KeyFile, KeyId},
    Credentials, KeyOptions,
};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

const WRAPPER_OWNER: &str = "YLMCL recovery";
const MAX_KEY_BYTES: u64 = 64 * 1024;

pub(super) fn validate_password(password: &str) -> Result<()> {
    // Match restic's interactive password input (which trims the ends).
    if password.len() > 1024
        || password.chars().count() < 16
        || password.chars().any(char::is_control)
        || password.trim() != password
    {
        return Err(
            "恢复口令至少需 16 个字符，不能包含控制字符或首尾空白。请使用唯一的长口令。".into(),
        );
    }
    Ok(())
}

#[derive(Serialize)]
struct Wrapper {
    id: String,
    created: Option<String>,
}

fn wrappers(vault: &Path) -> Result<Vec<Wrapper>> {
    if !vault.try_exists().map_err(err)? {
        return Ok(Vec::new());
    }
    inspect::plain(vault)?;
    let chunks = vault.join("chunks");
    let directory = chunks.join("keys");
    inspect::plain(&chunks)?;
    inspect::plain(&directory)?;
    let mut keys = Vec::new();
    for item in fs::read_dir(directory).map_err(err)? {
        let item = item.map_err(err)?;
        let name = item.file_name();
        let Some(id) = name.to_str().filter(|id| valid_id(id, 64)) else {
            continue;
        };
        let path = item.path();
        let meta = inspect::plain(&path)?;
        if !meta.is_file() || meta.len() > MAX_KEY_BYTES {
            return Err("备份仓库的恢复凭据文件无效，未修改仓库。".into());
        }
        let mut data = Vec::new();
        fs::File::open(&path)
            .map_err(err)?
            .take(MAX_KEY_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(err)?;
        let key = serde_json::from_slice::<KeyFile>(&data).map_err(err)?;
        if key.username.as_deref() == Some(WRAPPER_OWNER) {
            if hex::encode(Sha256::digest(&data)) != id {
                return Err("恢复凭据文件与记录不一致，未修改仓库。".into());
            }
            keys.push(Wrapper {
                id: id.into(),
                created: key.created.map(|date| date.to_string()),
            });
        }
    }
    keys.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.id.cmp(&b.id)));
    Ok(keys)
}

pub(crate) fn recovery_keys(dir: &Path) -> Result<Value> {
    let _lease = lock(dir, true)?;
    let vault = vault(dir);
    let repository = vault
        .try_exists()
        .map_err(err)?
        .then(|| vault.join("chunks"));
    Ok(json!({"keys": wrappers(&vault)?, "repository": repository}))
}

pub(crate) fn add_recovery_key(dir: &Path, password: &str) -> Result<Value> {
    validate_password(password)?;
    let _lease = lock(dir, false)?;
    let vault = ensure(dir)?;
    if wrappers(&vault)?.len() >= 8 {
        return Err("已保存 8 个恢复口令；请核对现有口令，再明确撤销不再需要的凭据。".into());
    }
    let repo = repo_at(&vault, false)?;
    let chunks = vault.join("chunks");
    let stage = tempfile::tempdir_in(&vault).map_err(err)?;
    fs::create_dir(stage.path().join("keys")).map_err(err)?;
    let config = chunks.join("config");
    inspect::plain(&config)?;
    fs::copy(&config, stage.path().join("config")).map_err(err)?;
    // The scratch repository shares only the encrypted config and the
    // in-memory key. Validate the exact new key with no fallback to old
    // passwords before its single standard key file becomes visible.
    let staged = local_repository(stage.path())?
        .open(&Credentials::Masterkey(repo.key()))
        .map_err(err)?;
    let id = staged
        .add_key(
            password,
            &KeyOptions::default()
                .username(Some(WRAPPER_OWNER.into()))
                .with_created(true),
        )
        .map_err(|_| "无法生成标准恢复凭据，原仓库未修改。")?;
    let reopened = local_repository(stage.path())?
        .open(&Credentials::password(password))
        .map_err(|_| "无法验证新恢复口令，原仓库未修改。")?;
    if reopened.key_id() != &Some(id) {
        return Err("无法确认新恢复凭据，原仓库未修改。".into());
    }
    let encoded = id.to_hex().to_string();
    let keys = chunks.join("keys");
    let mut tmp = tempfile::NamedTempFile::new_in(&keys).map_err(err)?;
    let data = fs::read(stage.path().join("keys").join(&encoded)).map_err(err)?;
    tmp.write_all(&data)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(err)?;
    tmp.persist_noclobber(keys.join(&encoded)).map_err(err)?;
    Ok(json!({"id":encoded}))
}

pub(crate) fn remove_recovery_key(dir: &Path, selected: &str) -> Result<Value> {
    if !valid_id(selected, 64) {
        return Err("恢复凭据编号无效。".into());
    }
    let _lease = lock(dir, false)?;
    let vault = vault(dir);
    if !wrappers(&vault)?.iter().any(|key| key.id == selected) {
        return Err("选定凭据不再是当前仓库中由启动器管理的凭据，请刷新。".into());
    }
    let id: KeyId = selected.parse().map_err(err)?;
    repo_at(&vault, false)?.delete_key(&id).map_err(err)?;
    Ok(json!({"removed":selected}))
}
