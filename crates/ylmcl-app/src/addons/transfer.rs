//! Carry ownership, not the composed filesystem. The retained objects are
//! leased until the consumer has copied and verified their bytes.
use super::*;
use ylmcl_contract::{PackAddonOffer, PackAddonSelection};

fn offer(layer: &Layer) -> Result<PackAddonOffer, CommandError> {
    use sha2::Digest;
    let serialized = serde_json::to_vec(layer).map_err(error)?;
    Ok(PackAddonOffer {
        id: layer.id,
        name: layer.name.clone(),
        witness: format!("{:x}", sha2::Sha256::digest(serialized)),
    })
}

pub(crate) fn offers(root: &Path) -> Result<Vec<PackAddonOffer>, CommandError> {
    ledger(root)?.layers.iter().rev().map(offer).collect()
}

pub(super) fn rebase_layers(
    old: &Ledger,
    selected: &[Layer],
) -> Result<(Ledger, BTreeSet<String>), CommandError> {
    let mut next = old.clone();
    next.generation = next
        .generation
        .checked_add(1)
        .ok_or_else(|| invalid("修订编号用尽。"))?;
    let mut touched = BTreeSet::new();
    let selected_ids: BTreeSet<_> = selected
        .iter()
        .map(|layer| layer.identity.as_str())
        .collect();
    let mut positions = Vec::new();
    let mut existing = BTreeMap::new();
    for (index, layer) in old.layers.iter().enumerate() {
        if selected_ids.contains(layer.identity.as_str()) {
            positions.push(index);
            existing.insert(layer.identity.as_str(), layer.id);
            touched.extend(layer.members.keys().cloned());
        }
    }
    // Only the selected slots are re-ordered. Unselected layers keep their
    // order and new slots are added above the existing target stack.
    for (index, source) in selected.iter().enumerate() {
        let mut layer = source.clone();
        layer.id = if let Some(id) = existing.get(source.identity.as_str()) {
            *id
        } else {
            next.generation = next
                .generation
                .checked_add(1)
                .ok_or_else(|| invalid("集合编号用尽。"))?;
            next.generation
        };
        touched.extend(layer.members.keys().cloned());
        if let Some(position) = positions.get(index) {
            next.layers[*position] = layer;
        } else {
            next.layers.push(layer);
        }
    }
    Ok((next, touched))
}

fn prepare_selection(
    root: &Path,
    ids: &[u64],
    expected: Option<&[PackAddonOffer]>,
    provide_files: bool,
) -> Result<Prepared, CommandError> {
    let selection: BTreeSet<_> = ids.iter().copied().collect();
    if selection.is_empty() || ids.len() != selection.len() {
        return Err(invalid("请选择至少一个不重复的附加集合。"));
    }
    let layers: Vec<_> = ledger(root)?
        .layers
        .into_iter()
        .filter(|l| selection.contains(&l.id))
        .collect();
    if layers.len() != selection.len() {
        return Err(invalid("来源集合已撤销，请刷新后重选。"));
    }
    if let Some(expected) = expected {
        let actual = layers
            .iter()
            .rev()
            .map(offer)
            .collect::<Result<Vec<_>, _>>()?;
        if actual != expected {
            return Err(invalid("选中的附加集合或相对顺序已更新，请重新预览候选。"));
        }
    }
    let files: BTreeSet<_> = layers
        .iter()
        .flat_map(|layer| layer.members.values())
        .collect();
    if layers.iter().map(|l| l.members.len()).sum::<usize>() > MAX_PATHS
        || files
            .iter()
            .try_fold(0_u64, |sum, m| sum.checked_add(m.size))
            .is_none_or(|bytes| bytes > MAX_BYTES)
    {
        return Err(invalid(
            "选中的集合合计超过本次 25,000 项或 1 GiB 材料上限，请分批复用。",
        ));
    }
    let mut owned = BTreeMap::new();
    for file in files {
        let path = checked_under(root, &object(file)?)?;
        let metadata = fs::symlink_metadata(&path).map_err(error)?;
        if !metadata.is_file() || metadata.len() != file.size {
            return Err(invalid("来源集合缺少完整的材料，不能使用游戏目录代替。"));
        }
        if provide_files {
            owned.insert(file.clone(), path);
        }
    }
    Ok(Prepared {
        source_root: Some(root.to_owned()),
        files: owned,
        layers,
        ..Default::default()
    })
}

impl AppService {
    async fn addon_snapshot(
        &self,
        from: &str,
        target: &Path,
        ids: Vec<u64>,
        expected: Option<Vec<PackAddonOffer>>,
        copy: bool,
    ) -> Result<Prepared, CommandError> {
        let (root, guard) = self.addon_scope(from)?;
        let target = target.canonicalize().map_err(error)?;
        if root == target {
            return Err(invalid("来源和目标不能共享同一个可写游戏目录。"));
        }
        let publication = ylmcl_orchestrator::lock_client_root(&root)
            .await
            .map_err(error)?;
        tokio::task::spawn_blocking(move || {
            let mut prepared = prepare_selection(&root, &ids, expected.as_deref(), copy)?;
            if copy {
                // The destination is a different root and both coordinators
                // fail fast on contention; opposite transfers cannot deadlock.
                prepared.source_lease = Some((guard, publication));
            }
            Ok(prepared)
        })
        .await
        .map_err(error)?
    }

    pub(super) async fn reused_input(
        &self,
        instance: &str,
        request: &AddonRequest,
        copy: bool,
    ) -> Result<Option<Prepared>, CommandError> {
        if let AddonEdit::Reuse {
            source_instance,
            ids,
        } = &request.edit
        {
            let target = instances::load(self.require_data_dir()?, instance)?.game_dir();
            return self
                .addon_snapshot(source_instance, &target, ids.clone(), None, copy)
                .await
                .map(Some);
        }
        Ok(None)
    }

    /// The import job already holds the hidden candidate's game write scope.
    /// A failure leaves that candidate unpublished, just like a failed pack merge.
    pub(crate) async fn inherit_addons(
        &self,
        source: &str,
        target: &Path,
        selection: &PackAddonSelection,
        protected: BTreeSet<String>,
    ) -> Result<(), CommandError> {
        let ids: Vec<_> = selection.offers.iter().map(|offer| offer.id).collect();
        let input = self
            .addon_snapshot(
                source,
                target,
                ids.clone(),
                Some(selection.offers.clone()),
                true,
            )
            .await?;
        let root = target.canonicalize().map_err(error)?;
        let _publication = ylmcl_orchestrator::lock_client_root(&root)
            .await
            .map_err(error)?;
        let request = AddonRequest {
            edit: AddonEdit::Reuse {
                source_instance: source.into(),
                ids,
            },
            cover: selection.cover,
            together: false,
        };
        let work_root = root.clone();
        let (input, decision) = tokio::task::spawn_blocking(move || {
            let (old, receipt) = read_ledger(&work_root)?;
            let decision = plan(
                &work_root,
                &old,
                receipt,
                &request,
                &input,
                Some(&protected),
            )?;
            Ok::<_, CommandError>((input, decision))
        })
        .await
        .map_err(error)??;
        if decision.preview.token.is_none() {
            return Err(invalid("候选附加内容无法安全发布。"));
        }
        publish(&root, input, decision).await
    }

    pub async fn export_addon(
        &self,
        instance: &str,
        id: u64,
        output: PathBuf,
    ) -> Result<(), CommandError> {
        if !output.is_absolute()
            || !output
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            return Err(invalid("请选择一个新的 ZIP 文件。"));
        }
        let (root, guard) = self.addon_scope(instance)?;
        let publication = ylmcl_orchestrator::lock_client_root(&root)
            .await
            .map_err(error)?;
        tokio::task::spawn_blocking(move || {
            use sha2::Digest;
            use std::io::{Read, Write};
            let (_guard, _publication) = (guard, publication);
            let parent = output
                .parent()
                .ok_or_else(|| invalid("请选择导出目录。"))?
                .canonicalize()
                .map_err(error)?;
            if parent.starts_with(&root) {
                return Err(invalid("请选择游戏目录之外的导出位置。"));
            }
            let target = parent.join(
                output
                    .file_name()
                    .ok_or_else(|| invalid("请选择导出文件名。"))?,
            );
            let input = prepare_selection(&root, &[id], None, true)?;
            let mut file = tempfile::NamedTempFile::new_in(parent).map_err(error)?;
            let mut zip = zip::ZipWriter::new(file.as_file_mut());
            let mut buffer = vec![0_u8; 128 * 1024];
            for (path, member) in &input.layers[0].members {
                zip.start_file(path, zip::write::SimpleFileOptions::default())
                    .map_err(error)?;
                let mut from = fs::File::open(&input.files[member])
                    .map_err(error)?
                    .take(member.size + 1);
                let mut hash = sha2::Sha256::new();
                let mut copied = 0;
                loop {
                    let n = from.read(&mut buffer).map_err(error)?;
                    if n == 0 {
                        break;
                    }
                    hash.update(&buffer[..n]);
                    zip.write_all(&buffer[..n]).map_err(error)?;
                    copied += n as u64;
                }
                if copied != member.size || format!("{:x}", hash.finalize()) != member.sha256 {
                    return Err(invalid("来源集合的材料校验失败，未发布导出文件。"));
                }
            }
            zip.finish().map_err(error)?.flush().map_err(error)?;
            file.as_file().sync_all().map_err(error)?;
            ylmcl_storage::atomic::publish_new_file(file, target).map_err(error)?;
            Ok(())
        })
        .await
        .map_err(error)?
    }
}
