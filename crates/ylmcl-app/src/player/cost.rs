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
    donors: MaterialLookup,
    cache: Option<PathBuf>,
}
impl Quote {
    fn new(service: &AppService, cache: Option<PathBuf>) -> Result<Self> {
        Ok(Self {
            result: InstallCost::default(),
            seen: Default::default(),
            donors: lookup(&service.require_data_dir()?.join("material-library.json"))
                .map_err(error)?,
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
            let local = sha
                .as_deref()
                .map_or(0, |s| self.donors.reusable_bytes(s, n));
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
        let (mut plan, cache, has_processors) =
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
                    let download = self.file_downloader(None)?.with_metadata_priority();
                    if download
                        .download_bounded(&spec, &destination, Default::default(), 16 << 20)
                        .await
                        .is_ok()
                    {
                        bytes = Some(bounded(&destination, 16 << 20)?);
                    }
                }
                if let Some(bytes) = bytes {
                    let value = serde_json::from_slice(&bytes).map_err(error)?;
                    ylmcl_core::install_plan::apply_asset_index(&mut plan, &value)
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
            q.result.unresolved = unresolved;
            for file in plan.download_files() {
                q.add(digest(&file), file.size, Some(&file.path(&plan.layout)))?;
            }
            Ok(q.result)
        })
        .await
        .map_err(error)?
    }
    pub(super) async fn pack_cost(&self, archive: &Path) -> Result<InstallCost> {
        let service = self.clone();
        let archive = archive.to_owned();
        let (bytes, curse) = tokio::task::spawn_blocking(move || {
            let mut pack = ylmcl_orchestrator::zip::PackArchive::open(&archive).map_err(invalid)?;
            if let Some(bytes) = pack
                .read_optional(ylmcl_core::MODRINTH_INDEX_ENTRY, 16 << 20)
                .map_err(invalid)?
            {
                return Ok((bytes, false));
            }
            Ok((pack.read("manifest.json", 16 << 20).map_err(invalid)?, true))
        })
        .await
        .map_err(error)??;
        let plan = if curse {
            crate::curseforge::pack::prepare(&bytes, || self.curseforge())
                .await?
                .0
        } else {
            ylmcl_core::parse_index(&serde_json::from_slice(&bytes).map_err(error)?)
                .map_err(error)?
        };
        tokio::task::spawn_blocking(move || {
            let mut q = Quote::new(&service, service.configured_file_cache(None)?)?;
            for f in plan.files {
                q.add(
                    (f.hash_format == "sha1").then_some(f.hash.as_str()),
                    f.size,
                    None,
                )?;
            }
            q.result.unresolved.push(format!(
                "仅估算整合包成员；Minecraft {}、Java 与加载器另计。",
                plan.minecraft
            ));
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
        let mut quote = self.pack_cost(&archive).await?;
        quote.unresolved.push(format!(
            "为核对成员清单已取得发行包（{} 字节）；不重复计入剩余下载量。",
            std::fs::metadata(archive).map_err(error)?.len()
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
        let active = receipts
            .into_iter()
            .filter(|r| {
                r.enabled
                    && (r.sha1.eq_ignore_ascii_case(&file.sha1)
                        || (r.source_id == request.source.id()
                            && (r.project_id == request.project_id
                                || file
                                    .dependencies
                                    .iter()
                                    .any(|d| d.project_id == r.project_id)
                                || r.dependencies.iter().any(|d| {
                                    d.project_id == request.project_id
                                        && d.kind == ylmcl_contract::DependencyKind::Incompatible
                                }))))
                    && ylmcl_storage::sha1_file_blocking(&instance.game_dir.join(&r.relative_path))
                        .is_ok_and(|sha| sha.eq_ignore_ascii_case(&r.sha1))
            })
            .collect::<Vec<_>>();
        let dependencies =
            resource_install::dependency_report(&active, request.source.id(), &file.dependencies);
        if dependencies
            .iter()
            .any(|d| d.state == ylmcl_contract::DependencyState::Incompatible)
            || active.iter().any(|r| {
                r.source_id == request.source.id()
                    && (r.project_id == request.project_id && r.file_id != request.file_id
                        || r.dependencies.iter().any(|d| {
                            d.kind == ylmcl_contract::DependencyKind::Incompatible
                                && d.project_id == request.project_id
                        }))
            })
        {
            conflicts.push("当前启用的资源中存在不同发行文件或明确声明的冲突。".into());
        }
        let local = active
            .iter()
            .find(|r| r.sha1.eq_ignore_ascii_case(&file.sha1))
            .map(|r| instance.game_dir.join(&r.relative_path));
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
