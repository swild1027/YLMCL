use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ylmcl_contract::{
    AppearanceSnapshot, AppearanceSource, AppearanceTarget, CommandError, ErrorCode, SkinModel,
    UpdateAppearanceRequest,
};
use ylmcl_storage::write_atomic_blocking;

use crate::AppService;

mod provider;
pub mod wardrobe;
pub(crate) use provider::warm_equipped_skin;

const MAX_PNG_BYTES: usize = 256 * 1024;
const MAX_APPEARANCE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct StoredAppearance {
    schema_version: u32,
    model: SkinModel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    png: Option<Vec<u8>>,
}

impl AppService {
    pub fn appearance_image_key(&self, png: &[u8]) -> Result<String, CommandError> {
        let dir = self.require_data_dir()?;
        crate::raster::cache(dir, png).map_err(|error| storage_error(dir, "cache skin", error))
    }
    pub fn appearance(&self, target: AppearanceTarget) -> Result<AppearanceSnapshot, CommandError> {
        self.local_appearance(target, false)
    }
    pub fn local_appearance(
        &self,
        target: AppearanceTarget,
        preview: bool,
    ) -> Result<AppearanceSnapshot, CommandError> {
        let data_dir = self.require_data_dir()?;
        let (display_name, uuid) = self.appearance_identity(&target)?;
        let file = local_file(data_dir, &target, &uuid, preview);
        let record = read_appearance(&file)?;
        let default_uuid = (!preview
            && record.as_ref().is_none_or(|r| r.png.is_none())
            && !online_target(&target))
        .then_some(uuid);
        let stored = match record {
            Some(stored) => stored,
            None => StoredAppearance {
                schema_version: 1,
                model: SkinModel::Classic,
                png: None,
            },
        };
        Ok(AppearanceSnapshot {
            target,
            display_name,
            default_uuid,
            model: stored.model,
            source: if stored.png.is_some() {
                AppearanceSource::Local
            } else {
                AppearanceSource::Default
            },
            png: stored.png,
        })
    }

    pub fn update_appearance(
        &self,
        request: UpdateAppearanceRequest,
    ) -> Result<AppearanceSnapshot, CommandError> {
        self.update_local_appearance(request, false)
    }
    pub fn update_local_appearance(
        &self,
        request: UpdateAppearanceRequest,
        preview: bool,
    ) -> Result<AppearanceSnapshot, CommandError> {
        let (_, uuid) = self.appearance_identity(&request.target)?;
        if let Some(png) = request.png.as_deref() {
            validate_skin_png(png, request.model)?;
        }
        let file = local_file(self.require_data_dir()?, &request.target, &uuid, preview);
        let bytes = serde_json::to_vec(&StoredAppearance {
            schema_version: 1,
            model: request.model,
            png: request.png,
        })
        .map_err(|error| storage_error(&file, "encode", error))?;
        write_atomic_blocking(&file, &bytes)
            .map_err(|error| storage_error(&file, "write", error))?;
        self.local_appearance(request.target, preview)
    }

    fn appearance_identity(
        &self,
        target: &AppearanceTarget,
    ) -> Result<(String, String), CommandError> {
        match target {
            AppearanceTarget::Offline => {
                Ok(("Player".to_string(), ylmcl_core::offline_uuid("Player")))
            }
            AppearanceTarget::Instance(id) => crate::instances::find(self.require_data_dir()?, id)?
                .find(id)
                .map(|instance| {
                    let i = instance.summary(false).identity;
                    (i.name, i.uuid)
                })
                .ok_or_else(|| {
                    CommandError::invalid_argument("instance disappeared; refresh and retry")
                }),
            AppearanceTarget::Account(id) => self
                .accounts()?
                .accounts
                .into_iter()
                .find(|account| account.account_id == *id)
                .map(|account| (account.player_name, account.player_uuid))
                .ok_or_else(|| {
                    CommandError::invalid_argument("account disappeared; refresh and retry")
                }),
        }
    }
}

// Every pre-upgrade wardrobe was explicitly launcher-only. Keep it available
// as an opt-in preview; never present it as the equipped account skin.
fn online_target(target: &AppearanceTarget) -> bool {
    matches!(target,AppearanceTarget::Account(id) if !id.starts_with("offline-"))
}
fn local_file(data: &Path, target: &AppearanceTarget, uuid: &str, preview: bool) -> PathBuf {
    if preview || online_target(target) {
        appearance_file(data, target)
    } else {
        data.join("appearances/offline-players")
            .join(format!("{}.json", encode_component(uuid)))
    }
}

fn appearance_file(data_dir: &Path, target: &AppearanceTarget) -> PathBuf {
    let (kind, id) = match target {
        AppearanceTarget::Offline => ("offline", "default".to_string()),
        AppearanceTarget::Instance(id) => ("instance", encode_component(id)),
        AppearanceTarget::Account(id) => ("account", encode_component(id)),
    };
    data_dir
        .join("appearances")
        .join(kind)
        .join(format!("{id}.json"))
}

fn encode_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn read_appearance(file: &Path) -> Result<Option<StoredAppearance>, CommandError> {
    let metadata = match fs::metadata(file) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(storage_error(file, "inspect", error)),
    };
    if metadata.len() > MAX_APPEARANCE_BYTES {
        return Err(CommandError::invalid_argument(format!(
            "appearance {} is too large; repair or remove it before saving",
            file.display()
        )));
    }
    let bytes = fs::read(file).map_err(|error| storage_error(file, "read", error))?;
    let stored: StoredAppearance = serde_json::from_slice(&bytes).map_err(|error| {
        CommandError::invalid_argument(format!(
            "appearance {} is invalid ({error}); left unchanged",
            file.display()
        ))
    })?;
    if stored.schema_version != 1 {
        return Err(CommandError::invalid_argument(format!(
            "appearance {} has an unsupported schema; left unchanged",
            file.display()
        )));
    }
    if let Some(png) = stored.png.as_deref() {
        validate_skin_png(png, stored.model)?;
    }
    Ok(Some(stored))
}

fn validate_skin_png(bytes: &[u8], model: SkinModel) -> Result<(), CommandError> {
    if bytes.len() < 33 || bytes.len() > MAX_PNG_BYTES {
        return Err(CommandError::invalid_argument(format!(
            "skin must be a PNG no larger than {MAX_PNG_BYTES} bytes"
        )));
    }
    if !bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10])
        || &bytes[12..16] != b"IHDR"
        || u32::from_be_bytes(bytes[8..12].try_into().unwrap()) != 13
    {
        return Err(CommandError::invalid_argument(
            "skin is not a valid PNG image",
        ));
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if width != 64 || !matches!(height, 32 | 64) {
        return Err(CommandError::invalid_argument(
            "skin must be a Minecraft Java 64x64 or legacy 64x32 PNG",
        ));
    }
    if height == 32 && model == SkinModel::Slim {
        return Err(CommandError::invalid_argument(
            "legacy 64x32 skins require the classic model",
        ));
    }
    Ok(())
}

fn storage_error(path: &Path, action: &str, error: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("cannot {action} appearance {}: {error}", path.display()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppConfig;
    use ylmcl_contract::CreateInstanceRequest;

    fn png(height: u32) -> Vec<u8> {
        let mut bytes = vec![137, 80, 78, 71, 13, 10, 26, 10];
        bytes.extend_from_slice(&13_u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&64_u32.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        bytes
    }

    fn service() -> (tempfile::TempDir, AppService) {
        let directory = tempfile::tempdir().unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(directory.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        (directory, service)
    }

    #[test]
    fn an_offline_appearance_persists_and_reset_keeps_the_model_choice() {
        let (_directory, service) = service();
        assert_eq!(
            service
                .appearance(AppearanceTarget::Offline)
                .unwrap()
                .source,
            AppearanceSource::Default
        );
        let updated = service
            .update_appearance(UpdateAppearanceRequest {
                target: AppearanceTarget::Offline,
                model: SkinModel::Slim,
                png: Some(png(64)),
            })
            .unwrap();
        assert_eq!(updated.source, AppearanceSource::Local);
        let reopened = AppService::new(AppConfig {
            data_dir: Some(_directory.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            reopened.appearance(AppearanceTarget::Offline).unwrap(),
            updated
        );
        let reset = reopened
            .update_appearance(UpdateAppearanceRequest {
                target: AppearanceTarget::Offline,
                model: SkinModel::Slim,
                png: None,
            })
            .unwrap();
        assert_eq!(reset.source, AppearanceSource::Default);
        assert_eq!(reset.model, SkinModel::Slim);
    }

    #[test]
    fn instance_appearance_uses_the_persisted_player_not_a_path_or_mock_account() {
        let (_directory, service) = service();
        let instance = service
            .create_instance(CreateInstanceRequest {
                player_name: Some("Offline_Player".to_string()),
                ..CreateInstanceRequest::new("Example", "1.20.1")
            })
            .unwrap();
        let target = AppearanceTarget::Instance(instance.id);
        let snapshot = service.appearance(target.clone()).unwrap();
        assert_eq!(snapshot.display_name, "Offline_Player");
        assert_eq!(snapshot.source, AppearanceSource::Default);
        service
            .update_appearance(UpdateAppearanceRequest {
                target: target.clone(),
                model: SkinModel::Classic,
                png: Some(png(32)),
            })
            .unwrap();
        assert_eq!(
            service.appearance(target).unwrap().source,
            AppearanceSource::Local
        );
        assert!(service
            .appearance(AppearanceTarget::Instance("../outside".to_string()))
            .is_err());
    }

    #[test]
    fn offline_identity_and_old_preview_never_replace_one_another() {
        let (_dir, svc) = service();
        let target = AppearanceTarget::Offline;
        let legacy = UpdateAppearanceRequest {
            target: target.clone(),
            model: SkinModel::Slim,
            png: Some(png(64)),
        };
        svc.update_local_appearance(legacy, true).unwrap();
        let real = svc.appearance(target.clone()).unwrap();
        assert!(real.png.is_none());
        assert_eq!(real.default_uuid, Some(ylmcl_core::offline_uuid("Player")));
        svc.update_appearance(UpdateAppearanceRequest {
            target: target.clone(),
            model: SkinModel::Classic,
            png: Some(png(32)),
        })
        .unwrap();
        assert_eq!(
            svc.local_appearance(target.clone(), true).unwrap().model,
            SkinModel::Slim
        );
        let same_player = svc
            .create_instance(CreateInstanceRequest {
                player_name: Some("Player".into()),
                ..CreateInstanceRequest::new("other", "1.20.1")
            })
            .unwrap();
        assert_eq!(
            svc.appearance(AppearanceTarget::Instance(same_player.id))
                .unwrap()
                .png,
            Some(png(32))
        );
    }

    #[test]
    fn invalid_images_and_corrupt_records_are_rejected_without_overwrite() {
        let (_directory, service) = service();
        for value in [Vec::new(), vec![0; 64], png(16), vec![0; MAX_PNG_BYTES + 1]] {
            assert!(service
                .update_appearance(UpdateAppearanceRequest {
                    target: AppearanceTarget::Offline,
                    model: SkinModel::Classic,
                    png: Some(value),
                })
                .is_err());
        }
        assert!(service
            .update_appearance(UpdateAppearanceRequest {
                target: AppearanceTarget::Offline,
                model: SkinModel::Slim,
                png: Some(png(32)),
            })
            .is_err());
        let file = local_file(
            _directory.path(),
            &AppearanceTarget::Offline,
            &ylmcl_core::offline_uuid("Player"),
            false,
        );
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"not an appearance").unwrap();
        assert!(service.appearance(AppearanceTarget::Offline).is_err());
        assert_eq!(fs::read(file).unwrap(), b"not an appearance");
    }
}
