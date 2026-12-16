use super::{AppService, AppearanceTarget, Portrait, SkinModel};
use gpui_kit::{
    AppContext as _, ClipboardItem, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use std::{fs, path::PathBuf, sync::Arc, time::Duration};

// The GPUI test platform holds clipboard items and URLs in memory. This walks
// the same click listener and async assignment path as the desktop, without
// touching the operating system clipboard, a website or an existing profile.
#[gpui_kit::test]
async fn website_buttons_hand_off_the_reviewed_png_and_never_open_for_a_stale_skin(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
    });
    let rt = tokio::runtime::Runtime::new().unwrap();
    let wait = Duration::from_secs(5);
    let png = include_bytes!("../../../../frontend/public/minecraft/26.2/slim/ari.png");
    for (provider, url) in [
        (
            "msa",
            "https://www.minecraft.net/msaprofile/mygames/editskin",
        ),
        ("littleskin", "https://littleskin.cn/skinlib/upload"),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("profile");
        let svc = Arc::new(
            AppService::new(ylmcl_app::AppConfig {
                data_dir: Some(data.clone()),
                ..Default::default()
            })
            .unwrap(),
        );
        let uuid = "123456781234123412341234567890ab";
        let id = format!("{provider}-{uuid}");
        let auth = data.join("auth/accounts.json");
        fs::create_dir_all(auth.parent().unwrap()).unwrap();
        fs::write(
            &auth,
            serde_json::json!({
                "schema_version":1,"generation":1,"accounts":[{
                    "account_id":id,"player_uuid":uuid,"player_name":"Chalice","needs_reauth":true
                }]
            })
            .to_string(),
        )
        .unwrap();
        let before = fs::read(&auth).unwrap();
        let record = svc.save_skin("雪 原", SkinModel::Slim, png).unwrap();
        let path = svc.saved_skin_file(&record).unwrap();
        let target = AppearanceTarget::Account(id);
        let mut model = None;
        let window = cx.open_window(size(px(1000.), px(730.)), |w, cx| {
            let view =
                cx.new(|cx| Portrait::new(svc.clone(), rt.handle().clone(), data.clone(), cx));
            view.update(cx, |s, cx| {
                s.visible = false; // No GPU surface is needed for the account controls.
                s.target = Some(target.clone());
                s.open_wardrobe(target.clone(), w, cx);
            });
            model = Some(view.clone());
            Root::new(view, w, cx)
        });
        let view = model.unwrap();
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find(("saved-skin", 0usize)).is_some()
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| {
            w.click(("saved-skin", 0usize), cx)
        })
        .unwrap();
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("wear-saved-skin").is_some()
        })
        .await;
        let assign = |cx: &mut TestAppContext| {
            cx.update_window(window.into(), |_, w, cx| w.click("wear-saved-skin", cx))
                .unwrap()
        };
        assign(cx);
        cx.wait_for(window.into(), wait, |_, cx| {
            view.read(cx)
                .collection
                .as_ref()
                .is_some_and(|b| matches!(b.result, Some(Ok(_))))
        })
        .await;
        assert_eq!(cx.opened_url().as_deref(), Some(url));
        let file = PathBuf::from(cx.read_from_clipboard().unwrap().text().unwrap());
        assert_eq!(file.canonicalize().unwrap(), path.canonicalize().unwrap());
        assert_eq!(&fs::read(file).unwrap(), png);
        if provider == "littleskin" {
            cx.update_window(window.into(), |_, w, cx| w.click("little-closet", cx))
                .unwrap();
            assert_eq!(
                cx.opened_url().as_deref(),
                Some("https://littleskin.cn/user/closet")
            );
        }
        cx.update(|cx| {
            cx.write_to_clipboard(ClipboardItem::new_string("keep this".to_owned()));
            cx.open_url("about:blank");
        });
        fs::write(&path, b"local edit").unwrap();
        assign(cx);
        cx.wait_for(window.into(), wait, |_, cx| {
            view.read(cx)
                .collection
                .as_ref()
                .is_some_and(|b| matches!(b.result, Some(Err(_))))
        })
        .await;
        assert_eq!(cx.opened_url().as_deref(), Some("about:blank"));
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "keep this"
        );
        assert_eq!(fs::read(&auth).unwrap(), before);
        assert_eq!(fs::read(&path).unwrap(), b"local edit");
    }
}
