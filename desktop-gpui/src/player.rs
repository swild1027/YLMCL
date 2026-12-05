use gpui_kit::{Image, ImageFormat};
use std::sync::Arc;
use ylmcl_app::AppService;
use ylmcl_contract::{InstanceSummary, SelectInstanceRequest, VersionCoverKind};

pub struct Row {
    pub instance: InstanceSummary,
    pub art: Arc<Image>,
}
pub struct Shelf {
    pub appearance: Result<ylmcl_contract::AppearanceTarget, String>,
    pub rows: Vec<Row>,
    pub selected: Option<String>,
    pub issues: Vec<String>,
}

pub async fn shelf(service: Arc<AppService>, select: Option<String>) -> Result<Shelf, String> {
    if let Some(id) = select {
        let service = service.clone();
        tokio::task::spawn_blocking(move || {
            service.select_instance(SelectInstanceRequest { instance_id: id })
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.message)?;
    }
    let list = service.open_instances().await.map_err(|e| e.message)?;
    tokio::task::spawn_blocking(move || {
        let mut issues: Vec<_> = list.issues.into_iter().map(|i| i.message).collect();
        let rows = list
            .instances
            .into_iter()
            .map(|instance| {
                let art = cover(&service, &instance).unwrap_or_else(|message| {
                    issues.push(format!("{} · {message}", instance.name));
                    fallback(&instance, false)
                });
                Row { instance, art }
            })
            .collect();
        let appearance = service
            .accounts()
            .map(|accounts| {
                use ylmcl_contract::AppearanceTarget::*;
                accounts
                    .selected_account_id
                    .map(Account)
                    .or_else(|| list.selected_instance_id.clone().map(Instance))
                    .unwrap_or(Offline)
            })
            .map_err(|e| e.message);
        if let Err(e) = &appearance {
            issues.push(format!("启动身份：{e}"));
        }
        Shelf {
            appearance,
            rows,
            selected: list.selected_instance_id,
            issues,
        }
    })
    .await
    .map_err(|e| e.to_string())
}

fn cover(service: &AppService, row: &InstanceSummary) -> Result<Arc<Image>, String> {
    let cover = service.version_cover(&row.id).map_err(|e| e.message)?;
    if let Some(path) = cover.image_path {
        let bytes = service
            .read_version_cover(&row.id, &path)
            .map_err(|e| e.message)?;
        let format = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            ImageFormat::Png
        } else if bytes.starts_with(&[255, 216, 255]) {
            ImageFormat::Jpeg
        } else if bytes.get(0..4) == Some(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            ImageFormat::Webp
        } else {
            return Err("无法读取封面图片".into());
        };
        Ok(Arc::new(Image::from_bytes(format, bytes)))
    } else {
        Ok(fallback(row, cover.kind == VersionCoverKind::Broken))
    }
}
fn fallback(row: &InstanceSummary, broken: bool) -> Arc<Image> {
    macro_rules! png {
        ($file:literal) => {
            include_bytes!(concat!("../../frontend/src/assets/covers/", $file)) as &[u8]
        };
    }
    let loader = row
        .components
        .iter()
        .find(|c| c.id != "game")
        .map(|c| c.id.as_str());
    let bytes = match (broken, loader) {
        (true, _) => png!("RedstoneBlock.png"),
        (_, Some("fabric")) => png!("Fabric.png"),
        (_, Some("forge")) => png!("Anvil.png"),
        (_, Some("neoforge")) => png!("NeoForge.png"),
        (_, Some("quilt")) => png!("Quilt.png"),
        _ => png!("crafting_table.png"),
    };
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ylmcl_app::AppConfig;
    use ylmcl_contract::CreateInstanceRequest;

    #[test]
    fn native_selection_survives_reopen_and_rejects_an_unknown_id() {
        let data = tempfile::tempdir().unwrap();
        let config = AppConfig {
            data_dir: Some(data.path().to_owned()),
            ..Default::default()
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let service = Arc::new(AppService::new(config.clone()).unwrap());
            let a = service
                .create_instance(CreateInstanceRequest::new("First", "1.21.1"))
                .unwrap();
            let b = service
                .create_instance(CreateInstanceRequest::new("Second", "1.21.11"))
                .unwrap();
            let view = shelf(service.clone(), Some(b.id.clone())).await.unwrap();
            assert_eq!(view.rows.len(), 2);
            assert_eq!(view.selected.as_deref(), Some(b.id.as_str()));
            assert_ne!(a.id, b.id);
            assert!(
                shelf(service.clone(), Some("missing-id".into()))
                    .await
                    .is_err()
            );
            drop(service);
            let reopened = Arc::new(AppService::new(config).unwrap());
            assert_eq!(shelf(reopened, None).await.unwrap().selected, Some(b.id));
        });
    }
}
