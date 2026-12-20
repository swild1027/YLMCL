//! Overlap extraction with downloads only when neither can supply the other.
use super::{
    blocking_checkpoint, reserve, CancelToken, CommandError, ErrorCode, ModpackPlan, OverridesDir,
    PackArchive, PackFormat,
};
use std::{future::Future, path::Path};

// Only freshly imported, fully addressed loose files can overlap extraction.
// An embedded candidate may satisfy the request on its own, including offline.
// Preserve the original path for overlays, shortcuts, aliases and other formats.
pub(super) fn eligible(
    archive: Option<&PackArchive>,
    overrides: &OverridesDir,
    plan: &ModpackPlan,
    source: &PackFormat,
) -> bool {
    let Some(zip) = archive else {
        return false;
    };
    if !matches!(source, PackFormat::CurseForge(..) | PackFormat::Modrinth(_))
        || plan.files.len() < 16
        || !overrides.archives.is_empty()
        || overrides.selected.is_some()
        || !overrides.mapped.is_empty()
        || overrides.dir.is_empty()
    {
        return false;
    }
    disjoint(zip.names(), &overrides.dir, plan)
}

fn disjoint<'a>(names: impl Iterator<Item = &'a str>, root: &str, plan: &ModpackPlan) -> bool {
    let mut targets = std::collections::HashSet::new();
    for file in &plan.files {
        let Some((parent, name)) = file.path.split_once('/') else {
            return false;
        };
        if !matches!(parent, "mods" | "resourcepacks" | "shaderpacks")
            || name.is_empty()
            || name.contains(['~', '/', '\\'])
            || !name.is_ascii()
            || file.downloads.is_empty()
            || !targets.insert(file.path.to_ascii_lowercase())
        {
            return false;
        }
    }
    let mut count = 0;
    for name in names {
        let Ok(rel) = Path::new(name).strip_prefix(Path::new(root)) else {
            continue;
        };
        let key = rel.to_string_lossy().replace('\\', "/").to_lowercase();
        if key.starts_with(".pack-download-")
            || matches!(key.as_str(), "mods" | "resourcepacks" | "shaderpacks")
                && !name.ends_with('/')
            || key.contains('~')
            || targets.contains(&key)
            || key.split_once('/').is_some_and(|(dir, rest)| {
                matches!(dir, "mods" | "resourcepacks" | "shaderpacks")
                    && (!rest.is_ascii() || rest.contains('/'))
            })
        {
            return false;
        }
        count += 1;
    }
    count >= 128
}

// Neither side may continue writing after the private instance is discarded.
// Both are polled on the same task. Keep progress on extraction until it finishes.
pub(super) async fn join<A, B>(
    extract: impl Future<Output = Result<A, CommandError>>,
    files: impl Future<Output = Result<B, CommandError>>,
    token: &CancelToken,
    extracted: impl FnOnce(),
) -> Result<(A, B), CommandError> {
    tokio::pin!(extract, files);
    tokio::select! {
        biased;
        result = &mut extract => match result {
            Ok(unpacked) => {
                extracted();
                Ok((unpacked, files.await?))
            }
            Err(error) => {
                token.cancel();
                let _ = files.await;
                Err(error)
            }
        },
        result = &mut files => match result {
            Ok(receipts) => {
                let unpacked = extract.await?;
                extracted();
                Ok((unpacked, receipts))
            }
            Err(error) => {
                token.cancel();
                let _ = extract.await;
                Err(error)
            }
        },
    }
}

// Both trees belong to a single unpublished import. Transfer just the files
// we requested. Never replace an overlay, publish scratch files, or reuse a
// receipt after copying. Any failure discards the entire candidate.
pub(super) fn publish(
    pending: tempfile::TempDir,
    game: &Path,
    paths: Vec<(String, Option<u64>)>,
    token: &CancelToken,
) -> Result<(), CommandError> {
    let fail = |e: std::io::Error| CommandError::new(ErrorCode::InstallFailed, e.to_string());
    for (name, size) in paths {
        blocking_checkpoint(token)?;
        let (from, meta) = reserve::checked_observation(pending.path(), &name)?;
        if !meta.is_some_and(|m| m.is_file() && size.is_none_or(|n| m.len() == n)) {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!("导入文件缺失或大小发生变化：{name}"),
            ));
        }
        let to = reserve::checked(game, &name)?;
        let parent = to
            .parent()
            .ok_or_else(|| CommandError::invalid_argument("文件位置无效"))?;
        std::fs::create_dir_all(parent).map_err(fail)?;
        ylmcl_storage::atomic::rename_noclobber_blocking(&from, &to).map_err(|e| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("无法放入整合包文件 {name}：{e}"),
            )
        })?;
    }
    pending.close().map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use ylmcl_core::modrinth::PackFile;
    #[test]
    fn embedded_candidates_and_ambiguous_paths_keep_extraction_first() {
        let mut plan = ModpackPlan {
            minecraft: "1.21.1".into(),
            loader: None,
            files: vec![PackFile {
                path: "mods/test.jar".into(),
                size: Some(5),
                hash_format: "sha1".into(),
                hash: "a".repeat(40),
                downloads: vec!["https://example.invalid/test.jar".into()],
            }],
        };
        let names: Vec<_> = (0..128)
            .map(|n| format!("overrides/config/{n}.cfg"))
            .collect();
        let check = |plan: &ModpackPlan, extra: &str| {
            disjoint(
                names.iter().map(String::as_str).chain([extra]),
                "overrides",
                plan,
            )
        };
        assert!(check(&plan, "overrides/mods/other.jar"));
        for name in [
            "mods/Test.jar",
            "MODS",
            "mods/Test.jar/data",
            "mods/é.jar",
            "mods/TES~1.JAR",
        ] {
            assert!(!check(&plan, &format!("overrides/{name}")));
        }
        plan.files.push(plan.files[0].clone());
        assert!(!check(&plan, "manifest.json"));
        plan.files.pop();
        plan.files[0].downloads.clear();
        assert!(!check(&plan, "manifest.json"));
    }
    #[tokio::test]
    async fn either_failure_stops_and_joins_the_sibling_without_cancelling_parent() {
        for zip_fails in [false, true] {
            let parent = CancelToken::default();
            let child = parent.child();
            let drained = std::cell::Cell::new(false);
            let task = |fails: bool| {
                let child = &child;
                let drained = &drained;
                async move {
                    if fails {
                        return Err(CommandError::invalid_argument("first"));
                    }
                    child.wait().await;
                    drained.set(true);
                    Ok(())
                }
            };
            let result = join(task(zip_fails), task(!zip_fails), &child, || {
                panic!("failed import")
            })
            .await;
            assert_eq!(result.unwrap_err().message, "first");
            assert!(drained.get() && !parent.is_cancelled());
        }
    }
    #[test]
    fn publish_moves_only_expected_files_and_refuses_a_late_overlay() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path();
        let target = game.join("mods/test.jar");
        let token = CancelToken::default();
        let transfer = |data: &[u8]| {
            let pending = tempfile::tempdir_in(game).unwrap();
            fs::create_dir(pending.path().join("mods")).unwrap();
            fs::write(pending.path().join("mods/test.jar"), data).unwrap();
            fs::write(pending.path().join("mods/unknown.jar"), b"extra").unwrap();
            publish(
                pending,
                game,
                vec![("mods/test.jar".into(), Some(4))],
                &token,
            )
        };
        assert!(transfer(b"short").is_err());
        assert!(!target.exists());
        transfer(b"good").unwrap();
        assert!(transfer(b"late").is_err());
        assert_eq!(fs::read(target).unwrap(), b"good");
        assert!(!game.join("mods/unknown.jar").exists());
        token.cancel();
        assert!(transfer(b"more").is_err());
        assert_eq!(fs::read_dir(game).unwrap().count(), 1);
    }
}
