use super::*;
use crate::{resource_install, source};
use std::collections::HashSet;
use ylmcl_contract::{AcquisitionCategory, ResourceInstallRequest};
use ylmcl_core::{ChecksumRef, PlannedFile};
use ylmcl_download::materials::{lookup, MaterialLookup};

fn add_bytes(total: &mut u64, n: u64) -> Result<()> {
    *total = total
        .checked_add(n)
        .ok_or_else(|| invalid("材料清单大小总和溢出。"))?;
    Ok(())
}
struct Quote {
    result: InstallCost,
    seen: HashSet<String>,
    donor_catalog: PathBuf,
    donors: Option<MaterialLookup>,
    cache: Option<PathBuf>,
}
impl Quote {
    fn new(service: &AppService, cache: Option<PathBuf>) -> Result<Self> {
        Ok(Self {
            result: InstallCost::default(),
            seen: Default::default(),
            donor_catalog: service.require_data_dir()?.join("material-library.json"),
            donors: None,
            cache,
        })
    }
    fn add(&mut self, sha: Option<&str>, size: Option<u64>, path: Option<&Path>) -> Result<()> {
        let sha = sha.map(str::to_ascii_lowercase);
        if sha.as_ref().is_some_and(|s| !self.seen.insert(s.clone())) {
            return Ok(());
        }
        self.result.materials += 1;
        if let Some(hash) = sha.as_deref() {
            let cached = self.cache.as_ref().map(|p| p.join(format!("{hash}.blob")));
            for (candidate, installed) in [(path, true), (cached.as_deref(), false)] {
                let Some(file) = candidate else {
                    continue;
                };
                let Ok(meta) = fs::metadata(file) else {
                    continue;
                };
                if !meta.is_file() || size.is_some_and(|n| n != meta.len()) {
                    continue;
                }
                if ylmcl_storage::sha1_file_blocking(file).is_ok_and(|s| s == hash) {
                    if installed {
                        add_bytes(&mut self.result.installed_bytes, meta.len())?;
                    } else {
                        add_bytes(&mut self.result.cache_bytes, meta.len())?;
                    }
                    return Ok(());
                }
            }
        }
        if let Some(n) = size {
            let local = sha.as_deref().map_or(0, |hash| {
                // A quote without an eligible miss never opens the donor
                // catalog. A broken optimization must not hide the cost.
                let donors = self
                    .donors
                    .get_or_insert_with(|| match lookup(&self.donor_catalog) {
                        Ok(index) => index,
                        Err(error) => {
                            ylmcl_storage::diagnostic!(
                                "optional material library unavailable for estimate: {error}"
                            );
                            self.result.unresolved.push(
                                "本机材料索引不可用，未计入这部分复用；下载仍可正常进行。".into(),
                            );
                            MaterialLookup::default()
                        }
                    });
                donors.reusable_bytes(hash, n)
            });
            add_bytes(&mut self.result.estimated_donor_bytes, local)?;
            add_bytes(&mut self.result.estimated_network_bytes, n - local)?;
        } else {
            self.result.unknown_sizes += 1;
        }
        Ok(())
    }
}
fn digest(file: &PlannedFile) -> Option<&str> {
    match &file.checksum {
        ChecksumRef::Sha1 { hex } => Some(hex),
        _ => None,
    }
}

impl AppService {
    pub(super) async fn install_cost(
        &self,
        request: ylmcl_contract::StartInstallRequest,
        components: Vec<ylmcl_contract::InstanceComponent>,
    ) -> Result<InstallCost> {
        let (mut plan, cache, has_processors, orchestrator, preview) =
            crate::install::quote_plan(self, request, components).await?;
        let mut unresolved = Vec::new();
        if let Some(index) = plan.asset_index.clone() {
            if let Some(sha) = digest(&index.file) {
                let mut bytes = None;
                for p in [
                    index.file.path(&plan.layout),
                    cache.join(format!("{sha}.blob")),
                ] {
                    if let Ok(data) = bounded(&p, 16 << 20) {
                        if ylmcl_storage::sha1_hex(&data).eq_ignore_ascii_case(sha) {
                            bytes = Some(data);
                            break;
                        }
                    }
                }
                if bytes.is_none() {
                    let temp = tempfile::tempdir().map_err(error)?;
                    let destination = temp.path().join("asset-index.json");
                    let spec = ylmcl_download::DownloadSpec::new(
                        index.file.sources.iter().map(|s| s.url.clone()),
                        sha,
                        index.file.size,
                    );
                    let download = self
                        .file_downloader(Some(&preview))?
                        .with_metadata_priority();
                    if download
                        .download_bounded(&spec, &destination, Default::default(), 16 << 20)
                        .await
                        .is_ok()
                    {
                        bytes = Some(bounded(&destination, 16 << 20)?);
                    }
                }
                if let Some(bytes) = bytes {
                    ylmcl_core::install_plan::apply_asset_index_bytes(&mut plan, &bytes)
                        .map_err(error)?;
                } else {
                    unresolved.push("资源索引未能核验，对象不计入已知字节。".into());
                }
            } else {
                unresolved.push("资源索引缺少固定摘要。".into());
            }
        }
        if has_processors {
            unresolved.push("加载器处理器额外输入与本地计算产物不在预计流量内。".into());
        }
        let service = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut q = Quote::new(&service, Some(cache))?;
            q.result.preview_network_bytes = Some(preview.transferred_network_bytes());
            q.result.unresolved = unresolved;
            for file in plan.download_files() {
                if file.role == ylmcl_core::FileRole::AssetObject {
                    if let (Some(sha), Some(size)) = (digest(&file), file.size) {
                        let key = sha.to_ascii_lowercase();
                        if q.seen.contains(&key) {
                            continue;
                        }
                        let target = file.path(&plan.layout);
                        if Some(target)
                            .into_iter()
                            .chain(q.cache.as_ref().map(|c| c.join(format!("{key}.blob"))))
                            .any(|path| {
                                fs::symlink_metadata(path)
                                    .is_ok_and(|m| m.is_file() && !is_link(&m) && m.len() == size)
                            })
                        {
                            q.seen.insert(key);
                            q.result.materials += 1;
                            add_bytes(&mut q.result.estimated_local_bytes, size)?;
                            continue;
                        }
                    }
                }
                let before = q.result.estimated_network_bytes;
                q.add(digest(&file), file.size, Some(&file.path(&plan.layout)))?;
                let remaining = q.result.estimated_network_bytes - before;
                if remaining > 0 && orchestrator.planned_donor(&file, &plan).is_some() {
                    q.result.estimated_network_bytes -= remaining;
                    add_bytes(&mut q.result.estimated_donor_bytes, remaining)?;
                }
            }
            Ok(q.result)
        })
        .await
        .map_err(error)?
    }
    pub(super) async fn pack_cost(&self, archive: &Path) -> Result<InstallCost> {
        let service = self.clone();
        let archive = archive.to_owned();
        enum PackInput {
            Modrinth(ylmcl_core::ModpackPlan),
            CurseForge(Vec<u8>),
        }
        let source = tokio::task::spawn_blocking(move || {
            let mut pack = ylmcl_orchestrator::zip::PackArchive::open(&archive).map_err(invalid)?;
            if let Some(bytes) = pack
                .read_optional(ylmcl_core::MODRINTH_INDEX_ENTRY, 16 << 20)
                .map_err(invalid)?
            {
                return crate::modpack::modrinth_file_plan(&pack, &bytes).map(PackInput::Modrinth);
            }
            Ok(PackInput::CurseForge(
                pack.read("manifest.json", 16 << 20).map_err(invalid)?,
            ))
        })
        .await
        .map_err(error)??;
        let plan = match source {
            PackInput::Modrinth(plan) => plan,
            PackInput::CurseForge(bytes) => {
                let (mut plan, _, _, _) =
                    crate::curseforge::pack::prepare(&bytes, || self.curseforge()).await?;
                plan.files = ylmcl_core::modrinth::resolve_pack_files(plan.files)
                    .map_err(|e| invalid(e.to_string()))?;
                plan
            }
        };
        let cache = service.configured_file_cache(None)?;
        let hints = service
            .installed_artifact_sources(
                plan.files
                    .iter()
                    .filter_map(|f| ylmcl_storage::FileHash::new(&f.hash_format, &f.hash).ok()),
                cache.as_deref(),
                None,
                Path::new(""),
            )
            .await;
        tokio::task::spawn_blocking(move || {
            let mut q = Quote::new(&service, cache)?;
            for f in plan.files {
                let before = q.result.estimated_network_bytes;
                q.add(
                    (f.hash_format == "sha1").then_some(f.hash.as_str()),
                    f.size,
                    None,
                )?;
                let remaining = q.result.estimated_network_bytes - before;
                if remaining > 0
                    && f.size.is_some_and(|n| {
                        ylmcl_storage::FileHash::new(&f.hash_format, &f.hash)
                            .is_ok_and(|key| hints.hint(&key, n).is_some())
                    })
                {
                    q.result.estimated_network_bytes -= remaining;
                    add_bytes(&mut q.result.estimated_donor_bytes, remaining)?;
                }
            }
            Ok(q.result)
        })
        .await
        .map_err(error)?
    }
    pub(super) async fn platform_cost(
        &self,
        request: ylmcl_contract::ModpackInstallRequest,
    ) -> Result<InstallCost> {
        let dir = self.require_data_dir()?;
        let job = crate::job::Job::new("quote-pack".into(), dir.into(), "查看整合包清单".into());
        let (file, extension, _) = self.resolve_pack_release(&job, &request).await?;
        let (archive, _lock) = self.stage_pack_archive(&job, &file, extension).await?;
        // Only remove the transport container under its claim, never the
        // player's retained archive or the separately leased cache blob.
        let container = tempfile::TempPath::try_from_path(&archive).map_err(error)?;
        let mut quote = self.pack_cost(&archive).await?;
        quote.preview_network_bytes = Some(job.transferred_network_bytes());
        quote.unresolved.push(format!(
            "为核对成员清单已取得发行包（{} 字节）；不重复计入剩余下载量。",
            std::fs::metadata(&container).map_err(error)?.len()
        ));
        Ok(quote)
    }
    pub(super) async fn resource_cost(
        &self,
        request: ResourceInstallRequest,
    ) -> Result<ResourceCost> {
        request.validate()?;
        let category = request
            .target
            .as_ref()
            .map_or(AcquisitionCategory::Mod, |t| t.category());
        let file = self
            .resolve_resource_install_file(&request, category)
            .await?;
        let service = self.clone();
        tokio::task::spawn_blocking(move || service.price_resource(request, category, file))
            .await
            .map_err(error)?
    }
    fn price_resource(
        &self,
        request: ResourceInstallRequest,
        category: AcquisitionCategory,
        file: crate::resource_source::ResolvedFile,
    ) -> Result<ResourceCost> {
        let instance = self.instance(&request.instance_id)?;
        let mut conflicts = Vec::new();
        if instance.game_version() != Some(request.game_version.as_str()) {
            conflicts.push("发行文件的游戏版本与实例不同。".into());
        }
        let mut unknown =
            vec!["依赖按启用且字节匹配的来源收据核对；无收据不证明手工安装的文件不存在。".into()];
        if category == AcquisitionCategory::Mod {
            match source::loader_component(&instance.components)? {
                None => conflicts.push("这个实例尚未声明 Mod 加载器。".into()),
                Some(_) if file.loaders.is_empty() => {
                    unknown.push("来源未给出适用的加载器。".into())
                }
                Some(loader) if !file.loaders.contains(&loader.id) => {
                    conflicts.push(format!("发行文件声明的加载器与 {} 不符。", loader.id))
                }
                Some(_) => {
                    unknown.push("加载器类型匹配；发布元数据不能据此确认具体加载器小版本。".into())
                }
            }
        }
        let receipts = resource_install::instance_receipts(
            self.require_data_dir()?,
            &instance.id,
            &instance.game_dir,
        );
        let dirs = crate::game_files::GameDirs::load(self.require_data_dir()?, &instance.id)?;
        let target = request.target.as_ref().map_or_else(
            || ylmcl_contract::ResourceInstallTarget::Mods {
                instance_id: instance.id.clone(),
            },
            Clone::clone,
        );
        let relative = dirs
            .writable
            .strip_prefix(&dirs.root)
            .map_err(error)?
            .join(target.relative_dir())
            .join(&file.file_name)
            .to_string_lossy()
            .replace('\\', "/");
        let assessment = resource_install::assess_dependency_transition(
            &instance.game_dir,
            &receipts,
            None,
            Some(resource_install::DependencySubject {
                source_id: request.source.id(),
                project_id: &request.project_id,
                version_id: &file.version_id,
                file_id: &request.file_id,
                relative_path: &relative,
                dependencies: &file.dependencies,
            }),
        );
        if let Some(problem) = assessment.blocking {
            conflicts.push(problem.message);
        }
        if assessment.unverified {
            unknown.push("有相关文件无法用来源收据验证；未据此判断它兼容或不兼容。".into());
        }
        let dependencies = assessment.dependencies;
        let local = receipts
            .iter()
            .filter(|r| r.sha1.eq_ignore_ascii_case(&file.sha1))
            .map(|r| instance.game_dir.join(&r.relative_path))
            .find(|p| {
                p.symlink_metadata().is_ok_and(|meta| meta.is_file())
                    && ylmcl_storage::sha1_file_blocking(p)
                        .is_ok_and(|sha| sha.eq_ignore_ascii_case(&file.sha1))
            });
        let mut q = Quote::new(self, self.configured_file_cache(None)?)?;
        q.add(
            Some(&file.sha1),
            (file.size != 0).then_some(file.size),
            local.as_deref(),
        )?;
        Ok(ResourceCost {
            file: file.file_name,
            cost: q.result,
            dependencies,
            conflicts,
            unknown,
        })
    }
}
