use super::{Target, origin::Origin, repair::Repair, update::Update};
use crate::file_work::FileWork;
use gpui_kit::{
    AppContext as _, Entity, Render, TestAppContext, WeakEntity, Window, WindowHandle,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{DownloadRecipe, ImportModpackRequest, InstanceSummary};

const WAIT: Duration = Duration::from_secs(4);
const ORIGINAL: &[u8] =
    include_bytes!("../../../../../fixtures/gpui-pack-maintenance/original.mrpack");
const CANDIDATE: &[u8] =
    include_bytes!("../../../../../fixtures/gpui-pack-maintenance/candidate.mrpack");

fn app(base: &Path) -> Arc<AppService> {
    Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(base.join("data")),
            ..Default::default()
        })
        .unwrap(),
    )
}
fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}
fn import(path: PathBuf) -> ImportModpackRequest {
    ImportModpackRequest {
        path,
        name: None,
        java: None,
        keep_repair_materials: Some(false),
        update_from: None,
    }
}

#[cfg(windows)]
#[gpui_kit::test]
async fn storage_desk_previews_deploys_and_exits_only_the_selected_instance(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, test::{TestEventExt, TestQueryExt}};
    use ylmcl_storage::deployment::CheckedFile;
    let tmp=tempfile::tempdir().unwrap();
    let svc=app(tmp.path());
    let rt=rt();
    let path=tmp.path().join("storage.mrpack");
    fs::write(&path,ORIGINAL).unwrap();
    let a=rt.block_on(svc.import_modpack(import(path.clone()))).unwrap().instance;
    let mut req=import(path);
    req.name=Some("同发行对照".into());
    let b=rt.block_on(svc.import_modpack(req)).unwrap().instance;
    let a_file=a.game_dir.join("mods/shared.jar");
    let b_file=b.game_dir.join("mods/shared.jar");
    let (w,_)=open(cx,svc.clone(),a.clone(),super::sharing::Panel::new);
    cx.wait_for(w.into(),WAIT,|w,_|w.try_find_by_label("选择另一个实例").is_some()).await;
    assert!(!tmp.path().join("data/managed-sharing").exists());
    cx.update_window(w.into(),|_,w,cx| {
        let at=w.find_by_label("选择另一个实例").bounds().center();
        w.pointer_down(at,MouseButton::Left,cx);w.pointer_up(at,MouseButton::Left,cx);
    }).unwrap();
    let option = gpui_kit::SharedString::from(format!("option-{}", b.id));
    cx.wait_for(w.into(), WAIT, |w, _| w.try_find(option.clone()).is_some()).await;
    cx.update_window(w.into(), |_, w, cx| w.click(option.clone(), cx)).unwrap();
    cx.wait_for(w.into(),WAIT,|w,_|w.try_find("sharing-deploy").is_some()).await;
    assert!(!tmp.path().join("data/managed-sharing").exists(),"preview does not enroll");
    cx.update_window(w.into(),|_,w,cx|w.click("sharing-deploy",cx)).unwrap();
    cx.wait_for(w.into(),WAIT,|w,_|w.try_find("sharing-leave").is_some()).await;
    assert_eq!(CheckedFile::open(&a_file).unwrap().state().unwrap().id,
        CheckedFile::open(&b_file).unwrap().state().unwrap().id);
    cx.update_window(w.into(),|_,w,cx|w.click("sharing-leave",cx)).unwrap();
    cx.update_window(w.into(),|_,w,cx|w.click("sharing-confirm",cx)).unwrap();
    cx.wait_for(w.into(),WAIT,|w,_|w.try_find("sharing-resume").is_some()).await;
    assert_eq!(CheckedFile::open(&a_file).unwrap().state().unwrap().links,1);
    assert_eq!(CheckedFile::open(&b_file).unwrap().state().unwrap().links,2);
    assert!(!a.game_dir.join(".ylmcl/managed-sharing.json").exists());
}
fn open<T: Render + 'static>(
    cx: &mut TestAppContext,
    app: Arc<AppService>,
    instance: InstanceSummary,
    build: impl FnOnce(Target, &mut Window, &mut gpui_kit::Context<T>) -> T,
) -> (WindowHandle<Root>, Entity<T>) {
    cx.update(gpui_kit::init);
    let mut form = None;
    let w = cx.open_window(size(px(940.), px(950.)), |w, cx| {
        let target = Target {
            instance,
            app,
            files: FileWork::Headless(cx.background_executor().clone()),
            desktop: WeakEntity::new_invalid(),
            window: w.window_handle(),
        };
        let view = cx.new(|cx| build(target, w, cx));
        form = Some(view.clone());
        Root::new(view, w, cx)
    });
    (w, form.unwrap())
}

#[gpui_kit::test]
async fn pack_upgrade_inherits_only_the_collection_checked_in_the_dialog(cx: &mut TestAppContext) {
    use ylmcl_app::addons::{AddonEdit, AddonRequest, LocalAddonSource};
    let temp = tempfile::tempdir().unwrap();
    let svc = app(temp.path());
    let runtime = rt();
    let original = temp.path().join("first.mrpack");
    let candidate = temp.path().join("second.mrpack");
    fs::write(&original, ORIGINAL).unwrap();
    fs::write(&candidate, CANDIDATE).unwrap();
    let source = runtime.block_on(svc.import_modpack(import(original))).unwrap().instance;
    for name in ["chosen", "omitted"] {
        let file = temp.path().join(format!("{name}.zip"));
        fs::write(&file, name.as_bytes()).unwrap();
        let request = AddonRequest {
            edit: AddonEdit::Install {
                name: name.into(),
                source: LocalAddonSource {
                    path: file, target: format!("resourcepacks/{name}.zip"), unpack_zip: false,
                },
            },
            cover: false,
            together: false,
        };
        let preview = runtime.block_on(svc.preview_addon(&source.id, request.clone())).unwrap();
        runtime.block_on(svc.apply_addon(&source.id, request, preview.token.unwrap())).unwrap();
    }
    let (window, form) = open(cx, svc.clone(), source, Update::new);
    cx.wait_for(window.into(), WAIT, |w, _| w.try_find("pack-origin-local").is_some()).await;
    cx.update_window(window.into(), |_, w, cx| w.click("choose-update-archive", cx)).unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![candidate]));
    cx.wait_for(window.into(), WAIT, |w, _| w.try_find("inherit-addon-1").is_some()).await;
    cx.update_window(window.into(), |_, w, cx| w.click("inherit-addon-1", cx)).unwrap();
    let DownloadRecipe::ImportPack(task) = cx.update(|cx| form.read(cx).recipe(cx).unwrap()) else {
        panic!("expected a local pack recipe");
    };
    let selection = task.pack.update_from.as_ref().unwrap().addons.as_ref().unwrap();
    assert_eq!(selection.offers.len(), 1);
    assert_eq!(selection.offers[0].name, "chosen");
    let next = runtime.block_on(svc.import_modpack(task.pack)).unwrap().instance;
    assert_eq!(fs::read(next.game_dir.join("resourcepacks/chosen.zip")).unwrap(), b"chosen");
    assert!(!next.game_dir.join("resourcepacks/omitted.zip").exists());
}

#[gpui_kit::test]
async fn addon_dialog_installs_a_chosen_file_and_then_withdraws_it(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let app = app(temp.path());
    let row = app.create_instance(ylmcl_contract::CreateInstanceRequest::new("附加测试", "1.20.1")).unwrap();
    let file = temp.path().join("hello.cfg");
    let written = row.game_dir.join("hello.cfg");
    fs::write(&file, b"player addon").unwrap();
    let (window, form) = open(cx, app, row, super::addons::Addons::new);
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.find("addon-pick-file").disabled() != Some(true)
    }).await;
    cx.update_window(window.into(), |_, w, cx| {
        form.update(cx, |view, cx| view.fixture_name("个人配置", w, cx));
        w.click("addon-pick-file", cx)
    }).unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![file]));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.find("addon-preview").disabled() != Some(true)
    }).await;
    cx.update_window(window.into(), |_, w, cx| w.click("addon-preview", cx)).unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.find("addon-apply").disabled() != Some(true)
    }).await;
    cx.update_window(window.into(), |_, w, cx| w.click("addon-apply", cx)).unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| w.try_find("addon-result").is_some()).await;
    assert_eq!(fs::read(&written).unwrap(), b"player addon");
    cx.update_window(window.into(), |_, w, cx| w.click("addon-撤销集合-1", cx)).unwrap();
    cx.update_window(window.into(), |_, w, cx| w.click("addon-preview", cx)).unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.find("addon-apply").disabled() != Some(true)
    }).await;
    cx.update_window(window.into(), |_, w, cx| w.click("addon-apply", cx)).unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| w.try_find("addon-result").is_some()).await;
    assert!(!written.exists());
}

#[gpui_kit::test]
async fn pack_maintenance_origin_uses_real_publication_and_relative_path_boundary(
    cx: &mut TestAppContext,
) {
    use ylmcl_storage::revision::{self, Material, Revision, RevisionHead};
    let tmp = tempfile::tempdir().unwrap();
    let app = app(tmp.path());
    let instance = app
        .create_instance(ylmcl_contract::CreateInstanceRequest::new(
            "有发布记录",
            "1.20.1",
        ))
        .unwrap();
    let root = &instance.game_dir;
    let marker = PathBuf::from("versions/1.20.1/1.20.1.json");
    fs::create_dir_all(root.join(marker.parent().unwrap())).unwrap();
    fs::write(root.join(&marker), "{}").unwrap();
    let head = RevisionHead {
        instance: instance.id.clone(),
        publication: "1234-1".into(),
        previous: None,
        registry_baseline: None,
        number: 1,
        marker,
        isolated: true,
        written: 1,
        reused: 0,
        network_bytes: 23,
        unix_ms: 2000,
    };
    let active = root.join(revision::head_path(&instance.id));
    let manifest = root.join(revision::manifest_path(&instance.id, &head.publication).unwrap());
    fs::create_dir_all(active.parent().unwrap()).unwrap();
    fs::write(&active, serde_json::to_vec(&head).unwrap()).unwrap();
    let record = Revision {
        head,
        documents: vec![("official".into(), "fixture digest".into())],
        materials: [(
            "libraries/kept.jar".into(),
            Material {
                sha1: "a".repeat(40),
                owned: false,
            },
        )]
        .into(),
    };
    let publication = serde_json::to_vec(&record).unwrap();
    fs::write(&manifest, &publication).unwrap();
    let (window, _) = open(cx, app, instance, Origin::new);
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("material-result").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("material-path", cx);
        w.input("libraries/kept.jar", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("material-path-result").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("material-publication", cx);
        assert!(w.try_find("copy-evidence").is_some());
        w.click("material-path", cx);
        w.press("ctrl-a", cx);
        w.input("../outside", cx);
        w.click("query-material", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("material-error").is_some()
    })
    .await;
    assert_eq!(fs::read(&manifest).unwrap(), publication);
}

#[gpui_kit::test]
async fn pack_maintenance_repairs_only_confirmed_missing_members_and_preserves_edits(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let app = app(temp.path());
    let runtime = rt();
    let original = temp.path().join("original.mrpack");
    let wrong = temp.path().join("unrelated.mrpack");
    fs::write(&original, ORIGINAL).unwrap();
    fs::write(&wrong, CANDIDATE).unwrap();
    let instance = runtime
        .block_on(app.import_modpack(import(original.clone())))
        .unwrap()
        .instance;
    let game = instance.game_dir.clone();
    let missing = game.join("mods/shared.jar");
    let disabled = game.join("mods/optional.jar.disabled");
    fs::remove_file(&missing).unwrap();
    fs::rename(game.join("mods/optional.jar"), &disabled).unwrap();
    fs::write(game.join("config/fixture.txt"), b"player edit").unwrap();
    let (window, _) = open(cx, app, instance, |target, _, cx| Repair::new(target, cx));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("choose-repair-source").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("choose-repair-source", cx)
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![wrong.clone()]));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("repair-error").is_some()
    })
    .await;
    assert!(!missing.exists());
    cx.update_window(window.into(), |_, w, cx| {
        w.click("choose-repair-source", cx)
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![original.clone()]));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("apply-pack-repair").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("repair-changed", cx))
        .unwrap();
    fs::write(&missing, b"external change after review").unwrap();
    cx.update_window(window.into(), |_, w, cx| w.click("apply-pack-repair", cx))
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("repair-error").is_some()
    })
    .await;
    assert_eq!(fs::read(&missing).unwrap(), b"external change after review");

    fs::remove_file(&missing).unwrap();
    cx.update_window(window.into(), |_, w, cx| w.click("refresh-repair", cx))
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("apply-pack-repair").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("apply-pack-repair", cx))
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("repair-notice").is_some()
    })
    .await;
    assert_eq!(fs::read(missing).unwrap(), b"archive-shared");
    assert_eq!(fs::read(disabled).unwrap(), b"archive-optional");
    assert_eq!(
        fs::read(game.join("config/fixture.txt")).unwrap(),
        b"player edit"
    );
}

#[gpui_kit::test]
async fn pack_maintenance_candidate_is_bound_and_creates_a_separate_instance(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let app = app(temp.path());
    let runtime = rt();
    let original = temp.path().join("original.mrpack");
    let candidate = temp.path().join("next.mrpack");
    fs::write(&original, ORIGINAL).unwrap();
    fs::write(&candidate, CANDIDATE).unwrap();
    let mut request = import(original.clone());
    request.keep_repair_materials = Some(true);
    let instance = runtime
        .block_on(app.import_modpack(request))
        .unwrap()
        .instance;
    let id = instance.id.clone();
    let game = instance.game_dir.clone();
    fs::create_dir_all(game.join("saves/world")).unwrap();
    fs::write(game.join("saves/world/level.dat"), b"original world").unwrap();
    fs::write(game.join("config/fixture.txt"), b"personalized").unwrap();
    let (window, form) = open(cx, app.clone(), instance, Update::new);
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("pack-origin-local").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("choose-update-archive", cx)
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![original.clone()]));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("pack-update-verdict").is_some()
    })
    .await;
    cx.update(|cx| {
        assert!(
            form.read(cx).recipe(cx).is_none(),
            "the same archive cannot become a new candidate"
        )
    });
    cx.update_window(window.into(), |_, w, cx| {
        w.click("choose-update-archive", cx)
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![candidate.clone()]));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.find("install-side-by-side").disabled() != Some(true)
    })
    .await;
    assert!(cx.update(|cx| {
        matches!(form.read(cx).recipe(cx), Some(DownloadRecipe::ImportPack(task))
            if task.pack.update_from.as_ref().is_some_and(|binding| binding.merge_token.is_none()))
    }), "the default is a clean parallel install");
    cx.update_window(window.into(), |_, w, cx| w.click("carry-pack-edits", cx))
        .unwrap();
    let DownloadRecipe::ImportPack(task) = cx.update(|cx| form.read(cx).recipe(cx).unwrap()) else {
        panic!("expected the shared local pack recipe")
    };
    assert_eq!(task.pack.path, candidate);
    let binding = task.pack.update_from.as_ref().unwrap();
    assert_eq!(binding.instance_id, id);
    assert!(
        binding.merge_token.is_some(),
        "nonconflicting edits can carry into the new instance"
    );
    // Execute the actual local importer with the GUI's bound recipe. Do not
    // fetch a JVM or game distribution in the headless fixture.
    fs::write(&candidate, ORIGINAL).unwrap();
    assert!(
        runtime
            .block_on(app.import_modpack(task.pack.clone()))
            .is_err()
    );
    fs::write(&candidate, CANDIDATE).unwrap();
    let next = runtime
        .block_on(app.import_modpack(task.pack))
        .unwrap()
        .instance;
    assert_ne!(next.id, id);
    assert_eq!(
        fs::read(game.join("saves/world/level.dat")).unwrap(),
        b"original world"
    );
    assert!(!next.game_dir.join("saves/world/level.dat").exists());
    assert_eq!(
        fs::read(next.game_dir.join("config/fixture.txt")).unwrap(),
        b"personalized"
    );
    assert!(next.game_dir.join("mods/new.jar").is_file());
    assert!(!game.join("mods/new.jar").exists());
}

#[cfg(windows)]
#[gpui_kit::test]
async fn storage_desk_revalidates_a_stale_exit_confirmation(cx: &mut TestAppContext) {
    use ylmcl_app::SharingAction;
    use ylmcl_storage::deployment::CheckedFile;

    let tmp = tempfile::tempdir().unwrap();
    let svc = app(tmp.path());
    let rt = rt();
    let path = tmp.path().join("storage.mrpack");
    fs::write(&path, ORIGINAL).unwrap();
    let a = rt
        .block_on(svc.import_modpack(import(path.clone())))
        .unwrap()
        .instance;
    let mut request = import(path);
    request.name = Some("同发行对照".into());
    let b = rt.block_on(svc.import_modpack(request)).unwrap().instance;
    rt.block_on(svc.managed_sharing(SharingAction::Enable))
        .unwrap();
    rt.block_on(svc.managed_sharing(SharingAction::Deploy {
        left: a.id.clone(),
        right: b.id.clone(),
        archive: None,
    }))
    .unwrap();
    let a_file = a.game_dir.join("mods/shared.jar");
    let b_file = b.game_dir.join("mods/shared.jar");
    let identity = |p: &Path| CheckedFile::open(p).unwrap().state().unwrap().id;
    let before = identity(&b_file);

    let (w, _) = open(cx, svc, a.clone(), super::sharing::Panel::new);
    cx.wait_for(w.into(), WAIT, |w, _| w.try_find("sharing-leave").is_some())
        .await;
    cx.update_window(w.into(), |_, w, cx| w.click("sharing-leave", cx))
        .unwrap();
    fs::rename(
        tmp.path().join("data/managed-sharing/ledger.json"),
        tmp.path().join("withheld-ledger.json"),
    )
    .unwrap();
    cx.update_window(w.into(), |_, w, cx| w.click("sharing-confirm", cx))
        .unwrap();
    cx.wait_for(w.into(), WAIT, |w, _| {
        w.try_find("sharing-unverified").is_some()
    })
    .await;
    cx.update_window(w.into(), |_, w, _| {
        assert!(w.try_find("sharing-migrate").is_some());
        assert!(w.try_find("sharing-confirm").is_none());
        assert!(w.try_find("sharing-progress").is_none());
    })
    .unwrap();
    assert!(a.game_dir.join(".ylmcl/managed-sharing.json").exists());
    assert_eq!(identity(&a_file), before);
    assert_eq!(identity(&b_file), before);
}
