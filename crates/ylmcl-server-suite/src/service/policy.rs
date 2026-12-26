//! Every operation on a registered server has one explicit route, file scope
//! and I/O class. A new variant must choose all three before it compiles.
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Operation {
    #[cfg(windows)]
    McdrReview,
    #[cfg(windows)]
    McdrPair,
    #[cfg(windows)]
    McdrUnpair,
    #[cfg(windows)]
    McdrLaunch,
    #[cfg(windows)]
    McdrStart,
    #[cfg(windows)]
    McdrExit,
    AddWorldHistoryRecoveryKey,
    ExportWorldHistory,
    RemoveWorldHistoryRecoveryKey,
    WorldHistoryRecoveryKeys,
    Clone,
    CompactWorldPoints,
    ExportMaterials,
    ForgetWorldPoint,
    Restore,
    RestoreWorldPoint,
    SaveBackupFile,
    SaveMaterial,
    BackupInventory,
    Backups,
    BookmarkPhoto,
    ExtensionEnvironment,
    ExtensionInventory,
    LatestBackup,
    MaintenanceRecord,
    Notebook,
    PendingSummary,
    PointActivity,
    PreviewBackupFile,
    ServerRequirements,
    VerifyBackup,
    WorldCards,
    WorldPointAssetSettings,
    WorldPointRestoreOptions,
    WorldPoints,
    CancelSchedule,
    CheckWorldCard,
    ClientJoinTarget,
    ClientReview,
    Command,
    Config,
    ConfirmWorldCheck,
    CreateOnlinePoint,
    CreateWorldPoint,
    Detach,
    Details,
    Diagnose,
    Disable,
    Discard,
    Handoff,
    History,
    Lineage,
    LinkedTarget,
    LoadTemplate,
    LogTail,
    Logs,
    Note,
    OnlinePointMode,
    Pending,
    Permissions,
    Plugins,
    Preferences,
    PreviewHandoff,
    PreviewMaintenance,
    PreviewRollback,
    PromotionDraft,
    RunEvidence,
    SavePreferences,
    SaveTemplate,
    Schedule,
    ScheduleInfo,
    Stage,
    StageCatalogFile,
    StageConfig,
    StageHangarFile,
    StageLocalExtension,
    Status,
    Templates,
    ToggleExtension,
    TrialCopies,
    ApplyWorldPoint,
    Backup,
    DiscardOnlinePoint,
    Maintain,
    Promote,
    RestoreScoped,
    SaveBookmark,
    SaveServerRequirements,
    SaveTodo,
    SaveWorldCard,
    SetOnlinePoints,
    Start,
    Stop,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Route {
    #[cfg(windows)]
    Mcdr,
    /// Passwords must never enter a durable request receipt.
    History,
    /// Material and backup operations independent of a running JVM.
    Archive,
    Query,
    Session,
    Recorded,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Root {
    None,
    Pin,
    /// Hold a directory guard and recover interrupted writes before changing a stopped game.
    Recover,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Work {
    Light,
    Bulk,
}

pub(super) struct Policy {
    pub route: Route,
    pub root: Root,
    pub work: Work,
}

impl Operation {
    pub fn parse(s: &str) -> Result<Self, String> {
        Self::deserialize(serde::de::value::StrDeserializer::<serde::de::value::Error>::new(s))
            .map_err(|_| "未知管理操作".to_owned())
    }

    pub fn policy(self) -> Policy {
        use Operation::*;
        use Root::{None, Pin, Recover};
        use Work::{Bulk, Light};
        let (route, root, work) = match self {
            #[cfg(windows)]
            McdrReview | McdrPair | McdrUnpair | McdrLaunch | McdrStart | McdrExit => {
                (Route::Mcdr, Pin, Light)
            }
            AddWorldHistoryRecoveryKey
            | RemoveWorldHistoryRecoveryKey
            | WorldHistoryRecoveryKeys => (Route::History, None, Light),
            ExportWorldHistory => (Route::History, None, Bulk),
            Clone | CompactWorldPoints | ExportMaterials | Restore | RestoreWorldPoint
            | SaveBackupFile | SaveMaterial => (Route::Archive, None, Bulk),
            ForgetWorldPoint => (Route::Archive, None, Light),
            BackupInventory | Backups | BookmarkPhoto | LatestBackup | MaintenanceRecord
            | Notebook | PendingSummary | PointActivity | PreviewBackupFile
            | ServerRequirements | WorldCards | WorldPoints => (Route::Query, None, Light),
            ExtensionEnvironment => (Route::Query, Pin, Bulk),
            ExtensionInventory | WorldPointAssetSettings | WorldPointRestoreOptions => {
                (Route::Query, Pin, Light)
            }
            VerifyBackup => (Route::Query, None, Bulk),
            CancelSchedule | Command | Detach | Diagnose | Discard | History | Lineage
            | LogTail | Logs | Note | Pending | PromotionDraft | RunEvidence | SaveTemplate
            | ScheduleInfo | Status | Templates | TrialCopies => (Route::Session, None, Light),
            CheckWorldCard | CreateOnlinePoint | CreateWorldPoint => (Route::Session, Pin, Bulk),
            ClientJoinTarget | ClientReview | Config | ConfirmWorldCheck | Details | Disable
            | Handoff | LinkedTarget | LoadTemplate | OnlinePointMode | Permissions | Plugins
            | Preferences | PreviewHandoff | PreviewMaintenance | PreviewRollback
            | SavePreferences | Schedule | Stage | StageCatalogFile | StageConfig
            | StageHangarFile | StageLocalExtension | ToggleExtension => {
                (Route::Session, Pin, Light)
            }
            ApplyWorldPoint | Backup | Maintain | RestoreScoped => (Route::Recorded, Recover, Bulk),
            DiscardOnlinePoint | SetOnlinePoints | Start => (Route::Recorded, Recover, Light),
            Promote | SaveBookmark | SaveTodo => (Route::Recorded, Pin, Light),
            SaveServerRequirements | Stop => (Route::Recorded, None, Light),
            SaveWorldCard => (Route::Recorded, None, Bulk),
        };
        Policy { route, root, work }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_passwords_never_route_through_receipts() {
        for name in [
            "addWorldHistoryRecoveryKey",
            "exportWorldHistory",
            "removeWorldHistoryRecoveryKey",
        ] {
            assert_eq!(
                Operation::parse(name).unwrap().policy().route,
                Route::History
            );
        }
        assert!(Operation::parse("newUntestedCommand").is_err());
        assert!(Operation::parse("Start").is_err());
    }
    #[test]
    fn file_and_status_routes_are_distinct() {
        for name in [
            "start",
            "backup",
            "restoreScoped",
            "maintain",
            "applyWorldPoint",
        ] {
            let policy = Operation::parse(name).unwrap().policy();
            assert_eq!(policy.route, Route::Recorded);
            assert_eq!(policy.root, Root::Recover);
        }
        for name in ["status", "logs", "logTail", "stop"] {
            let policy = Operation::parse(name).unwrap().policy();
            assert_eq!(policy.work, Work::Light);
            assert_eq!(policy.root, Root::None);
        }
        for name in [
            "preferences",
            "savePreferences",
            "stageConfig",
            "previewRollback",
            "details",
        ] {
            assert_eq!(Operation::parse(name).unwrap().policy().root, Root::Pin);
        }
    }
}
