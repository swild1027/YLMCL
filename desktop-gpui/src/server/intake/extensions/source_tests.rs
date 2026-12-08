use super::{Intake, Page, SourceChoice, SourceScope, Workspace};
use crate::{catalog_selection, file_work::FileWork, modules::Modules};
use gpui_kit::{
    AppContext as _, TestAppContext, px, size,
    component::Root,
    test::TestWindowExt,
};
use std::sync::Arc;
use ylmcl_app::{AppService, catalog_provider::CatalogProvider};

#[gpui_kit::test]
fn server_extension_sources_follow_resource_type_without_changing_saved_sets(
    cx: &mut TestAppContext,
) {
    let data = tempfile::tempdir().unwrap();
    let service = Arc::new(
        AppService::new(ylmcl_app::AppConfig {
            data_dir: Some(data.path().into()),
            ..Default::default()
        })
        .unwrap(),
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let handle = runtime.handle().clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        let mut prefs = crate::preferences::Preferences::default();
        for scope in [SourceScope::ServerPlugin, SourceScope::ServerMod] {
            prefs.sources.set(
                scope,
                SourceChoice::Only(catalog_selection::ProviderSet::default()),
            );
        }
        cx.set_global(prefs);
        crate::view::install_theme(crate::Page::Player, cx);
    });
    let mut intake = None;
    let window = cx.open_window(size(px(1050.), px(750.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let root = data.path().to_path_buf();
        let modules = cx.new(|cx| Modules::new(root.clone(), files, cx));
        let workspace = cx.new(|cx| {
            Workspace::new(
                root.clone(),
                service.clone(),
                handle.clone(),
                modules,
                w,
                cx,
            )
        });
        let view = cx.new(|cx| {
            let mut view = Intake::new(root, service, handle, workspace.downgrade(), w, cx);
            // Mount the real intake behind the workbench route; no signed
            // module or catalog network is required for this empty selection.
            view.page = Some(Page::Resources);
            view
        });
        intake = Some(view.clone());
        Root::new(view, w, cx)
    });
    cx.update_window(window.into(), |_, w, cx| {
        assert!(w.try_find("server-extension-source:hangar").is_some());
        assert!(w.try_find("server-extension-source:spigotmc").is_some());
        w.click("服务端模组", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window.into(), |_, w, cx| {
        assert!(w.try_find("server-extension-source:hangar").is_none());
        assert!(w.try_find("server-extension-source:spigotmc").is_none());
        assert!(w.try_find("server-extension-source:modrinth-v2").is_some());
        w.click("服务端插件", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = intake.unwrap();
        let e = &view.read(cx).extensions;
        assert_eq!(e.feed.selected_count(), 0);
        assert!(e.eligible().any(|p| p == CatalogProvider::Hangar));
    });
}
