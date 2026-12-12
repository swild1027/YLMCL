use super::*;
use std::io::Write;
use ylmcl_download::CancelToken;
use ylmcl_suite_ipc::creation::Journal;

#[tokio::test]
async fn a_server_pack_uses_its_verified_cache_but_not_an_unapproved_source() {
    let tmp = tempfile::tempdir().unwrap();
    let journal = Journal::new(tmp.path());
    let id = "abcabcabcabcabcabcabcabcabcabcab";
    let (host, _lease, _) = journal
        .start(id, Some(serde_json::json!({})), None)
        .unwrap();
    host.enter(Phase::Handoff).await.unwrap();
    let (run, _manager) = journal.attach(id, 1).unwrap();
    let build = Build::new(Some(run), CancelToken::default()).unwrap();
    let body = b"verified release fixture";
    let sha = ylmcl_storage::sha1_hex(body);
    fs::create_dir_all(journal.cache()).unwrap();
    fs::write(journal.cache().join(format!("{sha}.blob")), body).unwrap();
    for approved in [false, true] {
        let root = tmp.path().join(format!("stage-{approved}"));
        fs::create_dir(&root).unwrap();
        let archive = tmp.path().join(format!("input-{approved}.mrpack"));
        {
            let mut urls = vec!["http://127.0.0.1:1/not-an-authorized-server-source"];
            if approved {
                urls.push("https://cdn.modrinth.com/data/qa/versions/1/qa.jar");
            }
            let manifest = serde_json::json!({"formatVersion":1,"game":"minecraft","versionId":"1","name":"qa",
                "dependencies":{"minecraft":"1.20.1"},
                "files":[{"path":"mods/server.jar","hashes":{"sha1":sha},"fileSize":body.len(),"downloads":urls},
                         {"path":"mods/client.jar","hashes":{"sha1":sha},"fileSize":body.len(),"downloads":urls,"env":{"client":"required","server":"unsupported"}}]});
            let mut file = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
            file.start_file(
                "modrinth.index.json",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            file.write_all(&serde_json::to_vec(&manifest).unwrap())
                .unwrap();
            file.finish().unwrap();
        }
        let result = modrinth(&build, &archive, &root, "1.20.1", Vec::new()).await;
        if !approved {
            assert!(result.err().unwrap().contains("缺少可用的下载来源"));
            assert!(!root.join("mods/server.jar").exists());
        } else {
            assert!(result.unwrap().is_none());
            assert_eq!(fs::read(root.join("mods/server.jar")).unwrap(), body);
        }
        assert!(!root.join("mods/client.jar").exists());
    }
}
