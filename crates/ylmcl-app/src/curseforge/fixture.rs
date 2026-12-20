//! Deterministic offline input for the hosted download workbench. The fixture
//! never reads credentials and never overrides the production API endpoint.
use super::*;
use serde_json::json;
use std::{io::Write, path::Path};
use ylmcl_contract::{DownloadRecipe, ImportModpackRequest};

pub(super) fn metadata<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, CommandError> {
    let request = request
        .build()
        .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
    let mut rows = vec![];
    for (i, (name, content)) in [("Valley Structures", "village"), ("Map Compass", "compass")]
        .into_iter()
        .enumerate()
    {
        let id = 101 + i;
        rows.push(match request.url().path(){
            "/v1/mods"=>json!({"id":id,"classId":6,"name":name,"slug":name.to_ascii_lowercase().replace(' ',"-"),"summary":"","downloadCount":1,"dateModified":"2026-01-01","allowModDistribution":i==1,"links":{}}),
            "/v1/mods/files"=>json!({"id":id,"modId":id,"fileName":format!("{}-1.20.1.jar",name.replace(' ',"")),"displayName":name,"releaseType":1,"fileDate":"2026-01-01","fileLength":content.len(),"downloadCount":1,"isAvailable":i==0,"hashes":[{"algo":1,"value":ylmcl_storage::sha1_hex(content.as_bytes())}]}),
            _=>return Err(CommandError::invalid_argument("fixture only supports manifest resolution")),
        });
    }
    serde_json::from_value(json!({"data":rows}))
        .map_err(|e| CommandError::invalid_argument(e.to_string()))
}

impl crate::AppService {
    #[doc(hidden)]
    pub fn start_pack_file_fixture(&self, data: &Path) -> Result<String, CommandError> {
        let path = data.join("fixture.zip");
        let create = || -> std::io::Result<()> {
            let mut z = zip::ZipWriter::new(std::fs::File::create_new(&path)?);
            z.start_file("manifest.json", zip::write::SimpleFileOptions::default())?;
            z.write_all(json!({"manifestType":"minecraftModpack","manifestVersion":1,"minecraft":{"version":"1.20.1","modLoaders":[]},"overrides":"overrides","files":[{"projectID":101,"fileID":101,"required":true},{"projectID":102,"fileID":102,"required":true}]}).to_string().as_bytes())?;
            z.start_file(
                "overrides/config/valley.txt",
                zip::write::SimpleFileOptions::default(),
            )?;
            z.write_all(b"original")?;
            z.finish()?;
            Ok(())
        };
        create().map_err(|e| CommandError::invalid_argument(e.to_string()))?;
        self.start_download(DownloadRecipe::PreparePack(ImportModpackRequest {
            path,
            keep_repair_materials: None,
            update_from: None,
            name: Some("山谷探险 · 补件回放".into()),
            java: None,
        }))
        .map(|t| t.task_id)
    }
}

#[cfg(test)]
mod tests {
    use crate::{AppConfig, AppService};
    use std::{fs, path::Path, time::Duration};
    use ylmcl_contract::{
        CreateInstanceRequest, DownloadAction, DownloadTaskSnapshot, DownloadTaskState as State,
    };
    fn config(data: &Path) -> AppConfig {
        let inbox = data.join("downloads");
        fs::create_dir_all(&inbox).unwrap();
        AppConfig {
            data_dir: Some(data.into()),
            cache: Some(data.join("cache")),
            pack_fixture: true,
            pack_inbox: Some(inbox),
            modrinth_api_url: "disabled-for-fixture".into(),
            ..Default::default()
        }
    }
    async fn until(
        app: &AppService,
        id: &str,
        ok: impl Fn(&DownloadTaskSnapshot) -> bool,
    ) -> DownloadTaskSnapshot {
        for _ in 0..500 {
            let d = app.download_status(id).unwrap();
            if ok(&d) {
                return d;
            }
            assert_eq!(d.state, State::Running, "{d:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("timeout {:?}", app.download_status(id));
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn supplement_all_required_files_and_publish_only_verified_content() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let app = AppService::new(config(data)).unwrap();
        let id = app.start_pack_file_fixture(data).unwrap();
        let first = until(&app, &id, |d| d.phase == "awaiting_files").await;
        assert_eq!(first.required_files.len(), 2);
        assert!(first.required_files[0].reason.contains("分发"));
        assert!(first.required_files[1].reason.contains("不可用"));
        assert!(first.required_files[0]
            .page
            .ends_with("/valley-structures/files/101"));
        let file = data.join("translated-name.jar");
        fs::write(&file, "villagE").unwrap();
        let submit = || {
            app.supply_pack_files(&id, &first.execution_id, vec![file.clone()])
                .unwrap()
        };
        assert!(app
            .supply_pack_files(&id, "stale", vec![file.clone()])
            .is_err());
        submit();
        until(&app, &id, |d| {
            d.file_feedback
                .as_deref()
                .is_some_and(|s| s.contains("不符"))
        })
        .await;
        assert!(app.list_instances().unwrap().instances.is_empty());
        fs::write(&file, "village").unwrap();
        submit();
        until(&app, &id, |d| d.required_files.len() == 1).await;
        fs::write(data.join("downloads/MapCompass-1.20.1.jar"), "compass").unwrap();
        let done = until(&app, &id, |d| d.state == State::Succeeded).await;
        assert!(done.required_files.is_empty());
        let game = app
            .instance(done.instance_id.as_ref().unwrap())
            .unwrap()
            .game_dir;
        assert_eq!(
            fs::read(game.join("mods/ValleyStructures-1.20.1.jar")).unwrap(),
            b"village"
        );
        assert_eq!(
            fs::read(game.join("mods/MapCompass-1.20.1.jar")).unwrap(),
            b"compass"
        );
        assert_eq!(fs::read(file).unwrap(), b"village");
        assert_eq!(
            fs::read(game.join("config/valley.txt")).unwrap(),
            b"original"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn automatic_inputs_are_verified_and_cancel_does_not_delete_donors() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let app = AppService::new(config(data)).unwrap();
        let game = app
            .create_instance(CreateInstanceRequest::new("donor", "1.20.1"))
            .unwrap()
            .game_dir;
        fs::create_dir_all(game.join("mods")).unwrap();
        let donor = game.join("mods/renamed.jar");
        fs::write(&donor, b"compass").unwrap();
        let id = app.start_pack_file_fixture(data).unwrap();
        let d = until(&app, &id, |d| d.phase == "awaiting_files").await;
        assert_eq!(d.required_files.len(), 1);
        assert_eq!(d.required_files[0].project, "Valley Structures");
        assert!(app.control_download(&id, DownloadAction::Cancel).unwrap());
        let done = tokio::time::timeout(Duration::from_secs(5), app.wait_download(&id))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(done.state, State::Cancelled);
        assert!(app.list_downloads().tasks.is_empty());
        assert!(data.join("fixture.zip").is_file());
        assert_eq!(fs::read(donor).unwrap(), b"compass");
        assert_eq!(app.list_instances().unwrap().instances.len(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn interrupted_supplements_restore_from_verified_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let app = AppService::new(config(data)).unwrap();
        let id = app.start_pack_file_fixture(data).unwrap();
        let d = until(&app, &id, |d| d.phase == "awaiting_files").await;
        let supplied = data.join("first.jar");
        fs::write(&supplied, b"village").unwrap();
        app.supply_pack_files(&id, &d.execution_id, vec![supplied])
            .unwrap();
        until(&app, &id, |d| d.required_files.len() == 1).await;
        app.shutdown().await;
        drop(app);
        let app = AppService::new(config(data)).unwrap();
        assert_eq!(
            app.download_status(&id).unwrap().state,
            State::RequiresResume
        );
        app.retry_download(&id).unwrap();
        let next = until(&app, &id, |d| {
            d.phase == "awaiting_files" && d.required_files.len() == 1
        })
        .await;
        assert_eq!(next.required_files[0].project, "Map Compass");
        assert!(next.cache_hits.unwrap_or_default() >= 1);
        assert_ne!(d.execution_id, next.execution_id);
        app.control_download(&id, DownloadAction::Cancel).unwrap();
        app.wait_download(&id).await.unwrap();
    }
}
