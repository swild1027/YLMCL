//! A shareable reference is not a license to redistribute a JAR. Only emit public
//! CDN coordinates with matched local contents. Never embed configs, worlds or Mod binaries.
use crate::{environment::ResolvedEnvironment, resource_source, AppService};
use futures_util::{stream, StreamExt};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::Path,
};
use ylmcl_contract::{player::EnvironmentRecipe, CommandError};
fn error(e: impl std::fmt::Display) -> CommandError {
    CommandError::invalid_argument(e.to_string())
}
pub(crate) fn public_url(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    let parts: Vec<_> = url.path_segments().into_iter().flatten().collect();
    url.scheme() == "https"
        && url.host_str() == Some("cdn.modrinth.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && matches!(parts.as_slice(), ["data",project,"versions",version,file] if !project.is_empty()&&!version.is_empty()&&!file.is_empty())
}
fn filename(name: &str) -> bool {
    !name.contains(['/', '\\'])
        && name.to_ascii_lowercase().ends_with(".jar")
        && ylmcl_core::SafeRelativePath::parse(name).is_ok()
}
struct RecipeArtifact {
    row: ylmcl_contract::LocalModRow,
    sha1: Option<String>,
    sha512: Option<String>,
    recorded: Option<(String, String)>,
}

impl AppService {
    async fn recipe_reference(
        &self,
        item: RecipeArtifact,
        game: &str,
        loader: Option<&str>,
    ) -> Result<Value, Value> {
        let row = item.row;
        let (Some(sha1), Some(sha512)) = (item.sha1, item.sha512) else {
            return Err(json!({"reason":"unreadable","mod_id":null,"sha1":null}));
        };
        let mut public = None;
        if let Some((_, url)) = item
            .recorded
            .filter(|(digest, url)| digest == &sha1 && public_url(url))
        {
            // Only the file name from the public URL is shared, not the player's renamed jar.
            let name = reqwest::Url::parse(&url)
                .ok()
                .and_then(|u| u.path_segments()?.next_back().map(str::to_owned));
            if let Some(name) = name.and_then(|n| {
                percent_encoding::percent_decode_str(&n)
                    .decode_utf8()
                    .ok()
                    .map(|v| v.into_owned())
            }) {
                public = Some((name, url));
            }
        } else if row.source_id.as_deref() == Some("modrinth-v2")
            && row.sha1.as_ref() == Some(&sha1)
        {
            if let (Some(project), Some(file)) = (row.project_id.as_deref(), row.file_id.as_deref())
            {
                public = resource_source::resolve_file(
                    &self.client,
                    &self.config,
                    project,
                    game,
                    loader,
                    file,
                )
                .await
                .ok()
                .filter(|v| {
                    v.sha1.eq_ignore_ascii_case(&sha1)
                        && v.size == row.size_bytes
                        && row.version_id.as_deref() == Some(&v.version_id)
                })
                .map(|v| (v.file_name, v.url));
            }
        }
        match public.filter(|(name, url)| filename(name) && public_url(url)) {
            Some((name, url)) => Ok(json!({
                "path":format!("mods/{name}"),"hashes":{"sha1":sha1,"sha512":sha512},"fileSize":row.size_bytes,
                "downloads":[url],"env":{"client":"required","server":if row.metadata.client_only{"unsupported"}else{"optional"}}
            })),
            None => {
                let id = row.metadata.mod_ids.first().filter(|v| {
                    v.len() <= 128
                        && v.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
                });
                Err(json!({"mod_id":id,"sha1":sha1,"reason":"no_verified_public_source"}))
            }
        }
    }

    pub async fn environment_recipe(&self, id: &str) -> Result<EnvironmentRecipe, CommandError> {
        let service = self.clone();
        let instance = id.to_owned();
        let (env, retained) = tokio::task::spawn_blocking(move || {
            let view = ResolvedEnvironment::capture(
                &service,
                &instance,
                crate::environment::Projection::Recipe,
            )?;
            let retained = crate::modpack::recorded_public_mods(&service, &instance)?;
            Ok::<_, CommandError>((view, retained))
        })
        .await
        .map_err(error)??;
        let mut deps = BTreeMap::new();
        for (id, v) in &env.snapshot.components {
            crate::source::validate_segment(v, "recipe component")?;
            let key = match id.as_str() {
                "game" => "minecraft",
                "fabric" => "fabric-loader",
                "forge" => "forge",
                "neoforge" => "neoforge",
                "quilt" => "quilt-loader",
                _ => return Err(error("环境含无法写入 mrpack 的组件，不能生成可复现配方")),
            };
            if deps.insert(key, v.as_str()).is_some() {
                return Err(error("有重复的环境组件"));
            }
        }
        let game = *deps.get("minecraft").ok_or_else(|| error("缺少游戏版本"))?;
        if deps.len() > 2 {
            return Err(error("多个加载器不能明确投影到同一配方"));
        }
        let loader = env
            .snapshot
            .components
            .iter()
            .find(|(k, _)| k != "game")
            .map(|(k, _)| k.as_str());
        let work = env.rows.into_iter().map(|row| {
            let item = RecipeArtifact {
                sha1: env.snapshot.files.get(&row.file_name).cloned().flatten(),
                sha512: env.sha512.get(&row.row_id).cloned(),
                recorded: retained.get(&format!("mods/{}", row.file_name)).cloned(),
                row,
            };
            self.recipe_reference(item, game, loader)
        });
        let mut replies = stream::iter(work).buffer_unordered(4);
        let mut files = Vec::new();
        let mut manual = Vec::new();
        let mut paths = BTreeSet::new();
        while let Some(row) = replies.next().await {
            match row {
                Ok(f) => {
                    if !paths.insert(f["path"].as_str().unwrap().to_lowercase()) {
                        return Err(error("公开来源文件名冲突"));
                    }
                    files.push(f);
                }
                Err(m) => manual.push(m),
            }
        }
        files.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        manual.sort_by(|a, b| a["sha1"].as_str().cmp(&b["sha1"].as_str()));
        let version_id =
            ylmcl_storage::sha1_hex(&serde_json::to_vec(&env.snapshot).map_err(error)?);
        let index = json!({"formatVersion":1,"game":"minecraft","versionId":version_id,"name":format!("Minecraft {game} environment"),"dependencies":deps,"files":files});
        let token = ylmcl_storage::sha1_hex(
            &serde_json::to_vec(&(&index, &manual, env.incomplete)).map_err(error)?,
        );
        Ok(EnvironmentRecipe {
            index,
            manual,
            unreadable: env.incomplete,
            token,
        })
    }

    pub async fn export_environment_recipe(
        &self,
        id: &str,
        token: &str,
        target: &Path,
    ) -> Result<(), CommandError> {
        self.export_recipe_selection(id, token, target, &BTreeSet::new())
            .await
    }

    /// Indices address the confirmed sorted downloads followed by the manual list.
    /// Recompute the full token before applying any exclusion.
    pub async fn export_recipe_selection(
        &self,
        id: &str,
        token: &str,
        target: &Path,
        omitted: &BTreeSet<usize>,
    ) -> Result<(), CommandError> {
        if !target
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("mrpack"))
        {
            return Err(error("请选择 .mrpack 目标"));
        }
        let mut preview = self.environment_recipe(id).await?;
        if token != preview.token {
            return Err(error("文件或可用的公开来源已改变，请重新预览"));
        }
        if !omitted.is_empty() {
            let files = preview.index["files"]
                .as_array_mut()
                .ok_or_else(|| error("公开清单缺少下载条目"))?;
            if omitted
                .last()
                .is_some_and(|i| *i >= files.len() + preview.manual.len())
            {
                return Err(error("排除项已失效，请重新预览"));
            }
            let mut index = 0;
            let mut selected = |_: &Value| {
                let keep = !omitted.contains(&index);
                index += 1;
                keep
            };
            files.retain(&mut selected);
            preview.manual.retain(selected);
            preview.index["versionId"] = json!(ylmcl_storage::sha1_hex(
                &serde_json::to_vec(&(&preview.index, &preview.manual)).map_err(error)?
            ));
        }
        let target = target.to_owned();
        tokio::task::spawn_blocking(move || {
            let dir = target.parent().ok_or_else(|| error("没有输出目录"))?;
            let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(error)?;
            {
                let mut zip = zip::ZipWriter::new(temp.as_file_mut());
                let options = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored);
                zip.start_file("modrinth.index.json", options)
                    .map_err(error)?;
                serde_json::to_writer(&mut zip, &preview.index).map_err(error)?;
                if !preview.manual.is_empty() || preview.unreadable > 0 {
                    zip.start_file("ylmcl-manual.json", options)
                        .map_err(error)?;
                    serde_json::to_writer(
                        &mut zip,
                        &json!({"manual":preview.manual,"unreadable":preview.unreadable}),
                    )
                    .map_err(error)?;
                }
                zip.finish().map_err(error)?;
            }
            temp.flush().map_err(error)?;
            temp.as_file().sync_all().map_err(error)?;
            ylmcl_storage::atomic::publish_new_file(temp, target)
                .map_err(|e| error(format!("不能保存配方（不会覆盖已有文件）：{e}")))?;
            Ok(())
        })
        .await
        .map_err(error)?
    }
}
