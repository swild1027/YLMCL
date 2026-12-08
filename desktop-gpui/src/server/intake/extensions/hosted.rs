use super::*;
use ylmcl_contract::{HangarPluginRelease, HangarPluginSelection};

pub(super) struct Detail {
    provider: CatalogProvider,
    project: ResourceProject,
    releases: Option<Result<Vec<HangarPluginRelease>, String>>,
}

impl Intake {
    pub(super) fn open_hosted_project(
        &mut self, provider: CatalogProvider, project: ResourceProject,
        w: &mut Window, cx: &mut Context<Self>,
    ) {
        if !matches!(provider, CatalogProvider::Hangar | CatalogProvider::Spigot)
            || provider.project_link(&project).is_none()
        {
            return;
        }
        self.stop_read();
        self.extensions.feed.suspend();
        self.clear_extension_art(cx);
        self.extensions.project = None;
        self.extensions.note = None;
        self.extensions.return_row = Some((
            format!("{}:{}", provider.id(), project.project_id), cx.focus_handle(),
        ));
        self.extensions.hosted_project = Some(Detail { provider, project, releases: None });
        self.catalog_back.focus(w, cx);
        self.read_hosted_releases(cx);
        cx.notify();
    }

    fn read_hosted_releases(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = self.extensions.hosted_project.as_mut() else { return };
        if detail.provider != CatalogProvider::Hangar { return; }
        detail.releases = None;
        let project_id = detail.project.project_id.clone();
        let game = self.extensions.version.clone();
        let service = self.service.clone();
        self.load(
            async move { service.server_hangar_releases(&project_id, game.as_deref()).await.map_err(|e| e.message) },
            |s, result, _, cx| {
                if let Some(detail) = &mut s.extensions.hosted_project {
                    detail.releases = Some(result);
                    cx.notify();
                }
            },
            cx,
        );
    }

    fn use_hangar_file(&mut self, selection: HangarPluginSelection, stage: bool, cx: &mut Context<Self>) {
        let target = selection.game_version.as_deref().and_then(|game| self.extensions.target.stage_for("paper", game));
        if stage && target.is_none() { return; }
        let request = json!({"op":"extensionAcquireHangar","selection":selection,"stage":stage,"id":target});
        let info = if stage {
            "Hangar 文件已下载、已加入待执行改动；尚未安装到服务器。"
        } else {
            "Hangar 文件已下载并核对 SHA-256，已保存到本机下载库。"
        };
        self.extension_action(request, info.into(), cx);
    }

    pub(super) fn hosted_view(&self, detail: &Detail, cx: &mut Context<Self>) -> impl IntoElement {
        let provider = detail.provider;
        let row = &detail.project;
        let url = provider.project_link(row);
        let content = div().w_full().flex().flex_col().gap_3().pb_4()
            .child(div().flex().child(back("operator-hosted-back", "返回资源列表")
                .track_focus(&self.catalog_back)
                .on_click(cx.listener(|s, _, w, cx| {
                    s.stop_read();
                    s.extensions.hosted_project = None;
                    s.enter_extensions(cx);
                    crate::catalog_feed::restore_focus(s.extensions.return_row.as_ref().map(|r| r.1.clone()), w, cx);
                    cx.notify();
                }))))
            .child(subtitle(title(row))).child(hint(provider.provenance(), cx))
            .children(self.extension_editions(row, cx))
            .children(row.summary.clone().map(|summary| div().child(summary)))
            .children(url.map(|url| div().flex().child(Button::new("operator-hosted-source").outline()
                .label(if provider == CatalogProvider::Spigot { "打开 SpigotMC 发布页" } else { "打开 Hangar 发布页" })
                .on_click(move |_, _, cx| cx.open_url(&url)))));
        let body = if provider == CatalogProvider::Spigot {
            content.child(hint("Spiget 只提供索引；付费资源、外链和未能核验的文件由发布页交付。", cx))
        } else {
            let content = content.child(hint("仅显示 Hangar 托管、带 SHA-256 的 Paper 文件。加入维护后仍须应用改动才算安装。", cx));
            match &detail.releases {
                None => content.child(hint("正在读取 Hangar 版本…", cx)),
                Some(Err(message)) => content.child(error("hosted-release-error", message, cx))
                    .child(div().flex().child(Button::new("hosted-release-retry").outline().label("重试")
                        .on_click(cx.listener(|s, _, _, cx| s.read_hosted_releases(cx))))),
                Some(Ok(rows)) if rows.is_empty() => content.child(hint("没有满足当前版本条件的已校验 Paper 文件。", cx)),
                Some(Ok(rows)) => content.children(rows.iter().map(|file| {
                    let choice = file.selection.clone();
                    let stage = choice.game_version.as_deref().is_some_and(|game| self.extensions.target.stage_for("paper", game).is_some());
                    let key = format!("{}:{}", choice.project_id, choice.version);
                    let staging_choice = choice.clone();
                    div().flex().flex_wrap().items_center().gap_2().w_full().py_2()
                        .border_t_1().border_color(cx.theme().border)
                        .child(div().min_w_0().flex_1().truncate().child(format!("{} · {}", choice.version, file.file_name)))
                        .child(Button::new(SharedString::from(format!("hosted-download:{key}"))).outline().label("下载")
                            .disabled(self.extensions.writing)
                            .on_click(cx.listener(move |s, _, _, cx| s.use_hangar_file(choice.clone(), false, cx))))
                        .when(stage, |d| d.child(Button::new(SharedString::from(format!("hosted-stage:{key}")))
                            .primary().label("下载并准备安装").disabled(self.extensions.writing)
                            .on_click(cx.listener(move |s, _, _, cx| s.use_hangar_file(staging_choice.clone(), true, cx)))))
                })),
            }
        };
        div().id("operator-external-plugin-detail").flex_1().min_h_0().overflow_y_scroll().child(body)
    }
}
