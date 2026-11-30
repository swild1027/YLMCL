//! Anvil reads are deliberately offline and bounded. An unreadable/unrecognised
//! block entity is unknown, never a successful empty-inventory comparison.
use super::*;
use serde::{Deserialize, Serialize};

use ylmcl_core::world::probe;
fn container(world: &Path, p: &WorldPoint) -> Result<ContainerContents> {
    probe::container(world, p).map_err(invalid)
}
#[derive(Serialize, Deserialize)]
struct Review {
    world_stamp: String,
    passed: bool,
    note: String,
}
impl AppService {
    pub(super) fn save_card(
        &self,
        instance: &str,
        id: String,
        world: String,
        title: String,
        checks: Vec<WorldCheck>,
    ) -> Result<WorldCard> {
        if title.trim().is_empty() || title.len() > 512 || checks.is_empty() || checks.len() > 64 {
            return Err(invalid("验收卡需要标题和 1 到 64 项检查。"));
        }
        let i = instances::load(self.require_data_dir()?, instance)?;
        let _guard = self.stopped(&i)?;
        let root = checked_under(
            &crate::resource_install::resource_root(self.require_data_dir()?, instance)?.writable,
            &Path::new("saves").join(segment(&world)?),
        )?;
        if !root.is_dir() {
            return Err(invalid("存档目录不存在。"));
        }
        let _lock = super::experiments::world_lock(&root)?;
        let mut expected = Vec::new();
        for check in &checks {
            expected.push(match check {
                WorldCheck::Container { point } => Some(container(&root, point)?),
                WorldCheck::Manual { point, description } => {
                    probe::region(&root, point).map_err(invalid)?;
                    if description.trim().is_empty() || description.len() > 2048 {
                        return Err(invalid("需要人工验收说明。"));
                    }
                    None
                }
            });
        }
        let card = WorldCard {
            id,
            instance_id: instance.into(),
            world,
            title,
            checks,
            expected,
        };
        insert(
            &item_path(&self.player_dir(instance, "cards")?, &card.id)?,
            &card,
        )?;
        Ok(card)
    }
    fn card_trial(&self, instance: &str, card: &str, trial: &str) -> Result<(WorldCard, PathBuf)> {
        let info = self.trial(trial)?;
        let card: WorldCard = read_json(&item_path(&self.player_dir(instance, "cards")?, card)?)?;
        if info.origin_instance_id != card.instance_id
            || info.spec.world.as_ref() != Some(&card.world)
            || card.expected.len() != card.checks.len()
        {
            return Err(invalid("验收卡与试验副本的来源不符。"));
        }
        let root =
            crate::resource_install::resource_root(self.require_data_dir()?, trial)?.writable;
        Ok((
            card.clone(),
            checked_under(&root, &Path::new("saves").join(segment(&card.world)?))?,
        ))
    }
    pub(super) fn check_world(&self, instance: &str, id: &str, trial: &str) -> Result<WorldReport> {
        let (card, root) = self.card_trial(instance, id, trial)?;
        let _guard = self.stopped(&instances::load(self.require_data_dir()?, trial)?)?;
        let _lock = super::experiments::world_lock(&root)?;
        let mut results = Vec::new();
        let mut stamp = None;
        for (index, check) in card.checks.iter().enumerate() {
            let (state, detail, observed) = match check {
                WorldCheck::Container { point } => match container(&root, point) {
                    Ok(value) => (
                        if Some(&value) == card.expected[index].as_ref() {
                            "passed"
                        } else {
                            "changed"
                        },
                        "离线读取容器类型、物品标识与总数。".into(),
                        Some(value),
                    ),
                    Err(e) => ("unknown", e.message, None),
                },
                WorldCheck::Manual { description, .. } => {
                    let path =
                        item_path(&self.player_dir(trial, "reviews")?, &review_key(id, index))?;
                    if path.is_file() {
                        let review: Review = read_json(&path)?;
                        if stamp.is_none() {
                            stamp = Some(super::experiments::world_stamp(&root)?);
                        }
                        if Some(&review.world_stamp) == stamp.as_ref() {
                            (
                                if review.passed {
                                    "player_confirmed"
                                } else {
                                    "player_failed"
                                },
                                review.note,
                                None,
                            )
                        } else {
                            ("manual", format!("副本已有变化；{description}"), None)
                        }
                    } else {
                        ("manual", description.clone(), None)
                    }
                }
            };
            results.push(CheckResult {
                state: state.into(),
                detail,
                observed,
            });
        }
        Ok(WorldReport {
            trial_id: trial.into(),
            card,
            results,
        })
    }
    pub(super) fn review_world(
        &self,
        trial: &str,
        id: &str,
        index: usize,
        passed: bool,
        note: String,
    ) -> Result<()> {
        let info = self.trial(trial)?;
        let (card, root) = self.card_trial(&info.origin_instance_id, id, trial)?;
        if !matches!(card.checks.get(index), Some(WorldCheck::Manual { .. })) || note.len() > 2048 {
            return Err(invalid("只能记录指定人工检查项的实际观察。"));
        }
        let _guard = self.stopped(&instances::load(self.require_data_dir()?, trial)?)?;
        let _lock = super::experiments::world_lock(&root)?;
        save(
            &item_path(&self.player_dir(trial, "reviews")?, &review_key(id, index))?,
            &Review {
                world_stamp: super::experiments::world_stamp(&root)?,
                passed,
                note,
            },
        )
    }
}
fn review_key(id: &str, index: usize) -> String {
    ylmcl_storage::sha1_hex(format!("{id}:{index}").as_bytes())
}
