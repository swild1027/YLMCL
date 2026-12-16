//! The same player workbench is called by the CLI and native shell.
mod cost;
mod experiments;
pub(crate) use experiments::group_inputs;
pub(crate) use experiments::world_lock;
pub(crate) fn world_files(
    dir: &Path,
    out: &mut std::collections::BTreeMap<PathBuf, String>,
) -> Result<()> {
    let mut facts = std::collections::BTreeMap::new();
    experiments::tree(dir, None, Path::new("world"), &mut facts)?;
    for (rel, hash) in facts {
        out.insert(rel.strip_prefix("world").map_err(error)?.to_owned(), hash);
    }
    Ok(())
}
mod metrics;
mod records;
pub mod world_management;
mod worlds;
use crate::{instances, runtime, AppService};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use ylmcl_contract::{player::*, CommandError, ErrorCode};
type Result<T> = std::result::Result<T, CommandError>;

fn error(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, e.to_string())
}
fn invalid(e: impl Into<String>) -> CommandError {
    CommandError::invalid_argument(e.into())
}
fn now() -> u64 {
    crate::resource_install::now_ms()
}
fn key(id: &str) -> Result<&str> {
    if id.is_empty()
        || id.len() > 96
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        Err(invalid("需要有效的记录编号。"))
    } else {
        Ok(id)
    }
}
fn item_path(dir: &Path, id: &str) -> Result<PathBuf> {
    Ok(dir.join(format!(
        "{}.json",
        ylmcl_storage::sha1_hex(key(id)?.as_bytes())
    )))
}
fn read_json<T: DeserializeOwned>(p: &Path) -> Result<T> {
    serde_json::from_reader(std::io::BufReader::new(fs::File::open(p).map_err(error)?))
        .map_err(error)
}
fn save<T: Serialize>(p: &Path, v: &T) -> Result<()> {
    ylmcl_storage::write_atomic_blocking(p, &serde_json::to_vec(v).map_err(error)?).map_err(error)
}
fn insert<T: Serialize>(p: &Path, v: &T) -> Result<()> {
    let dir = p.parent().ok_or_else(|| invalid("记录目录无效"))?;
    fs::create_dir_all(dir).map_err(error)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(error)?;
    serde_json::to_writer(&mut tmp, v).map_err(error)?;
    tmp.flush().map_err(error)?;
    tmp.as_file().sync_all().map_err(error)?;
    ylmcl_storage::atomic::publish_new_file(tmp, p).map_err(error)?;
    Ok(())
}
fn list<T: DeserializeOwned>(dir: &Path) -> Result<Vec<T>> {
    if !dir.try_exists().map_err(error)? {
        return Ok(vec![]);
    }
    let mut paths = Vec::new();
    for row in fs::read_dir(dir).map_err(error)? {
        let row = row.map_err(error)?;
        if row.file_type().map_err(error)?.is_file()
            && row.path().extension().is_some_and(|ext| ext == "json")
        {
            paths.push(row.path());
        }
    }
    paths.sort();
    paths.iter().map(|p| read_json(p)).collect()
}
fn bounded(p: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(p)
        .map_err(error)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() as u64 > limit {
        return Err(invalid("文件超过这个操作的读取上限。"));
    }
    Ok(bytes)
}
fn segment(s: &str) -> Result<&str> {
    let safe = ylmcl_core::SafeRelativePath::parse(s).map_err(error)?;
    if Path::new(safe.as_str()).components().count() != 1
        || s.contains(['/', '\\', ':'])
        || s == "."
        || s == ".."
    {
        return Err(invalid("需要单个目录名。"));
    }
    Ok(s)
}
pub(crate) fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
pub(crate) fn checked_under(root: &Path, relative: &Path) -> Result<PathBuf> {
    let mut p = root.to_owned();
    for c in relative.components() {
        let std::path::Component::Normal(s) = c else {
            return Err(invalid("路径越出资料目录。"));
        };
        p.push(s);
        match fs::symlink_metadata(&p) {
            Ok(meta) if is_link(&meta) => {
                return Err(invalid(format!("路径包含链接：{}", p.display())))
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(error(e)),
        }
    }
    Ok(p)
}
impl AppService {
    fn player_dir(&self, instance: &str, section: &str) -> Result<PathBuf> {
        let data = self.require_data_dir()?;
        instances::load(data, instance)?;
        Ok(data
            .join("player-records")
            .join(ylmcl_storage::sha1_hex(instance.as_bytes()))
            .join(section))
    }
    fn stopped(&self, instance: &instances::LoadedInstance) -> Result<runtime::GameWriteGuard> {
        runtime::GameWriteGuard::acquire(
            &self.coordination,
            runtime::SessionScope::for_instance(instance),
            runtime::BusyOwner::Config("player-workbench".into()),
        )
    }
    pub async fn player_tool(&self, request: PlayerRequest) -> Result<PlayerResult> {
        use PlayerRequest as Q;
        match request {
            Q::EnvironmentRecipe { instance_id } => Ok(PlayerResult::Recipe(
                self.environment_recipe(&instance_id).await?,
            )),
            Q::ExportEnvironmentRecipe {
                instance_id,
                token,
                target,
            } => {
                self.export_environment_recipe(&instance_id, &token, &target)
                    .await?;
                Ok(PlayerResult::Done)
            }
            Q::InstallCost { instance_id } => Ok(PlayerResult::Cost(
                self.install_cost(
                    ylmcl_contract::StartInstallRequest::for_instance(instance_id),
                    vec![],
                )
                .await?,
            )),
            Q::GameCost {
                version,
                game_dir,
                components,
            } => {
                if !game_dir.is_absolute() {
                    return Err(invalid("请选择准备安装的绝对目录。"));
                }
                Ok(PlayerResult::Cost(
                    self.install_cost(
                        ylmcl_contract::StartInstallRequest::new(version, game_dir),
                        components,
                    )
                    .await?,
                ))
            }
            Q::PlatformPackCost { request } => {
                Ok(PlayerResult::Cost(self.platform_cost(request).await?))
            }
            Q::PackCost { archive } => Ok(PlayerResult::Cost(self.pack_cost(&archive).await?)),
            Q::ResourceCost { request } => {
                Ok(PlayerResult::Resource(self.resource_cost(request).await?))
            }
            Q::RunTrial {
                trial_id,
                timeout_ms,
            } => Ok(PlayerResult::Run(
                self.run_trial(&trial_id, timeout_ms).await?,
            )),
            other => {
                let service = self.clone();
                tokio::task::spawn_blocking(move || service.player_disk(other))
                    .await
                    .map_err(error)?
            }
        }
    }
    fn player_disk(&self, request: PlayerRequest) -> Result<PlayerResult> {
        use PlayerRequest as Q;
        use PlayerResult as R;
        let catalog = self.require_data_dir()?.join("material-library.json");
        use ylmcl_download::materials as m;
        match request {
            Q::ListDonors => Ok(R::Donors(m::roots(&catalog).map_err(error)?)),
            Q::IndexDonor { root } => {
                Ok(R::Indexed(m::index_root(&catalog, &root).map_err(error)?))
            }
            Q::ForgetDonor { root } => {
                m::forget_root(&catalog, &root).map_err(error)?;
                Ok(R::Done)
            }
            Q::MakeMap { file } => Ok(R::Map(m::make_map(&file).map_err(error)?)),
            Q::RememberMap { map } => {
                m::put_map(&catalog, map).map_err(error)?;
                Ok(R::Done)
            }
            Q::CheckServerRequirements {
                local,
                requirements,
            } => Ok(R::Multiplayer(crate::checklist::compare_declarations(
                &local,
                None,
                &requirements,
            )?)),
            Q::CompareForServer {
                local,
                friend,
                requirements,
            } => Ok(R::Multiplayer(crate::checklist::server_comparison(
                &local,
                &friend,
                &requirements,
            )?)),
            Q::PlanModTrials {
                instance_id,
                candidates,
            } => Ok(R::ModTrialPlan(
                self.mod_trial_plan(&instance_id, &candidates)?,
            )),
            Q::SuggestTrials {
                instance_id,
                attempt_id,
            } => Ok(R::Diagnosis(
                self.suggest_trials(&instance_id, &attempt_id)?,
            )),
            Q::ListTrials { instance_id } => Ok(R::Trials(self.list_trials(&instance_id)?)),
            Q::CreateTrial { spec } => Ok(R::Trial(self.create_trial(spec)?)),
            Q::TrialRuns { trial_id } => Ok(R::Runs(self.trial_runs(&trial_id)?)),
            Q::TrialReport {
                baseline_id,
                variant_id,
            } => Ok(R::Experiment(self.trial_report(&baseline_id, &variant_id)?)),
            Q::CaptureMetric {
                trial_id,
                run,
                scenario,
                warm,
                metric,
                csv,
            } => Ok(R::Sample(self.capture_metric(
                &trial_id,
                &run,
                scenario,
                warm,
                metric,
                csv.as_deref(),
            )?)),
            Q::CompareMetrics {
                baseline_id,
                variant_id,
                scenario,
                warm,
                metric,
            } => Ok(R::Benchmark(self.compare_metrics(
                &baseline_id,
                &variant_id,
                &scenario,
                warm,
                metric,
            )?)),
            Q::SaveCard {
                instance_id,
                id,
                world,
                title,
                checks,
            } => Ok(R::Card(self.save_card(
                &instance_id,
                id,
                world,
                title,
                checks,
            )?)),
            Q::ListCards { instance_id } => {
                Ok(R::Cards(list(&self.player_dir(&instance_id, "cards")?)?))
            }
            Q::CheckWorld {
                instance_id,
                card_id,
                trial_id,
            } => Ok(R::World(self.check_world(
                &instance_id,
                &card_id,
                &trial_id,
            )?)),
            Q::ReviewWorld {
                trial_id,
                card_id,
                index,
                passed,
                note,
            } => {
                self.review_world(&trial_id, &card_id, index, passed, note)?;
                Ok(R::Done)
            }
            Q::BeginEnvironmentEdit {
                instance_id,
                id,
                target,
            } => Ok(R::Edit(self.begin_edit(&instance_id, &id, target)?)),
            Q::SealEnvironmentEdit { instance_id, id } => Ok(R::Edit(self.environment_edit(
                &instance_id,
                &id,
                true,
                false,
            )?)),
            Q::UndoEnvironmentEdit {
                instance_id,
                id,
                apply,
            } => Ok(R::Edit(self.environment_edit(
                &instance_id,
                &id,
                false,
                apply,
            )?)),
            Q::ListEnvironmentEdits { instance_id } => Ok(R::Edits(self.edit_ids(&instance_id)?)),
            Q::PinMoment {
                instance_id,
                id,
                note,
                screenshot,
            } => Ok(R::Moment(self.pin_moment(
                &instance_id,
                id,
                note,
                screenshot.as_deref(),
            )?)),
            Q::ListMoments { instance_id } => {
                let mut moments: Vec<Moment> = list(&self.player_dir(&instance_id, "moments")?)?;
                moments.sort_by_key(|m| std::cmp::Reverse(m.created_ms));
                Ok(R::Moments(moments))
            }
            Q::MomentImage { instance_id, id } => {
                Ok(R::Image(self.moment_image(&instance_id, &id)?))
            }
            _ => Err(invalid("该操作需要异步任务。")),
        }
    }
}
