//! Read records under the task lease, reconcile interrupted executions and avoid retaining cold results.
use super::{
    acquire_path_lease, error, is_active, publication, CommandError, Deserialize,
    DownloadTaskSummary, Path, PathBuf, StageState, State, TaskEntry, TaskRecord,
};
// Successful records dominate cold history. Validate their entire schema once
// without materializing a result tree. Only resumable/failed records need
// the full payload, including any outstanding publication intent.
pub(super) fn history_entry(bytes: &[u8], path: PathBuf) -> Result<TaskEntry, CommandError> {
    let record: TaskRecord<DiscardJson> = decode_typed_record(bytes)?;
    if record.facts.state == State::Succeeded {
        return Ok(TaskEntry::Succeeded {
            summary: record.facts.summary(),
            path,
            completed_here: false,
        });
    }
    drop(record);
    let mut record = decode_record(bytes)?;
    record.path = Some(path);
    restore_record(&mut record)?;
    Ok(TaskEntry::restored(record))
}

// Unlike IgnoredAny, deserialize_any validates number ranges, UTF-8 and the
// nesting limit just like Value. Do not keep every child of a discarded result.
struct DiscardJson;
impl<'de> Deserialize<'de> for DiscardJson {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_any(Self)
    }
}
impl<'de> serde::de::Visitor<'de> for DiscardJson {
    type Value = Self;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<Self>()?.is_some() {}
        Ok(self)
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        while map.next_entry::<Self, Self>()?.is_some() {}
        Ok(self)
    }
}

pub(super) fn decode_record(bytes: &[u8]) -> Result<TaskRecord, CommandError> {
    decode_typed_record(bytes)
}

pub(super) fn read_completed_record(
    summary: &DownloadTaskSummary,
    path: &Path,
    completed_here: bool,
) -> Result<TaskRecord, CommandError> {
    let bytes = std::fs::read(path)
        .map_err(|e| error(format!("cannot read task record {}: {e}", path.display())))?;
    let mut record = decode_record(&bytes)
        .map_err(|e| error(format!("cannot read task record {}: {e}", path.display())))?;
    if record.facts.task_id != summary.task_id
        || record.facts.execution_id != summary.execution_id
        || record.facts.state != State::Succeeded
    {
        // A compacted receipt lookup may observe a replaced file. It isn't
        // an authority to recover or rewrite a different execution.
        return Err(error("下载历史记录已更改，请重新打开启动器。"));
    }
    if completed_here && record.facts.result.is_none() {
        return Err(error("下载任务缺少已保存的结果。"));
    }
    record.path = Some(path.to_owned());
    Ok(record)
}

fn decode_typed_record<R: serde::de::DeserializeOwned>(
    bytes: &[u8],
) -> Result<TaskRecord<R>, CommandError> {
    let record: TaskRecord<R> = serde_json::from_slice(bytes).map_err(|e| error(e.to_string()))?;
    if record.schema_version != 1 {
        return Err(error(format!(
            "unsupported task schema {}",
            record.schema_version
        )));
    }
    Ok(record)
}

pub(super) fn restore_record(record: &mut TaskRecord) -> Result<(), CommandError> {
    record.live = false;
    if !record.needs_reconciliation() {
        return Ok(());
    }
    let path = record.path.clone().expect("restored record has a path");
    let _lease = match acquire_path_lease(Some(&path)) {
        Ok(lease) => lease,
        Err(e) => {
            record.foreign = true;
            record.foreign_reason = Some(e.message);
            return Ok(());
        }
    };
    // The first read was outside the lease. Do not overwrite a newer attempt.
    *record = read_locked_record(&path, &record.facts.task_id)?;
    Ok(())
}

pub(super) fn read_locked_record(
    path: &Path,
    expected_id: &str,
) -> Result<TaskRecord, CommandError> {
    let bytes = std::fs::read(path).map_err(|e| error(e.to_string()))?;
    decode_locked_record(path, &bytes, expected_id)
}

pub(super) fn decode_locked_record(
    path: &Path,
    bytes: &[u8],
    expected_id: &str,
) -> Result<TaskRecord, CommandError> {
    let mut record = decode_record(bytes)?;
    if record.facts.task_id != expected_id {
        return Err(error("任务记录的身份已改变，请重新核对。"));
    }
    record.path = Some(path.to_owned());
    if record.needs_reconciliation() {
        recover_abandoned_attempt(&mut record)?;
        if record.facts.state == State::Succeeded {
            ylmcl_storage::write_atomic_blocking(
                path,
                &serde_json::to_vec(&record).map_err(|e| error(e.to_string()))?,
            )
            .map_err(|e| error(e.to_string()))?;
        }
    }
    Ok(record)
}

fn recover_abandoned_attempt(record: &mut TaskRecord) -> Result<(), CommandError> {
    publication::recover(record)?;
    if record.facts.result.is_some() {
        record.facts.state = State::Succeeded;
        record.facts.phase = "succeeded".into();
        record.facts.execution.reason = None;
        record.facts.execution.failed_files.clear();
        record.facts.execution.failed_files_dropped = 0;
        // A recovered terminal task has no live workers or resumable controls.
        record.facts.execution.activity = None;
        record.publication_intent = None;
        for stage in &mut record.facts.stages {
            if stage.state == StageState::Active {
                stage.state = StageState::Done;
            }
        }
        if let Some(prepared) = record.prepared_result.take() {
            record.facts.result = Some(prepared);
        }
        record.facts.error = None;
        record.owned_instance = None;
    } else if is_active(record.facts.state) {
        record.facts.state = if record.cancel_requested {
            State::Cancelled
        } else {
            State::RequiresResume
        };
        record.facts.execution.reason = Some(
            if record.cancel_requested {
                "cancelled by request"
            } else {
                "execution interrupted; explicit resume required"
            }
            .into(),
        );
    }
    Ok(())
}
