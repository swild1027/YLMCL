//! Acknowledgements, use notes and licences travel inside the executable.
//! Only links compiled into this binary can open the browser.
use super::*;
use gpui_kit::component::dialog::DialogEntrance;

const THANKS: &str = include_str!("../../assets/thanks.txt");

fn projects() -> impl Iterator<Item = (&'static str, &'static str)> {
    THANKS
        .trim()
        .split("\n\n")
        .skip(1)
        .filter_map(|section| section.split_once('\n'))
}

fn project(link: &'static str) -> Option<(&'static str, &'static str)> {
    let (name, url) = link.split_once("  ")?;
    let path = url.strip_prefix("https://github.com/")?;
    let (org, repo) = path.split_once('/')?;
    let slug = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    };
    (slug(org) && slug(repo)).then_some((name, url))
}

fn contents(cx: &App) -> Div {
    let mut list = ui::column()
        .gap_4()
        .child(ui::note(THANKS.lines().next().unwrap_or_default(), cx));
    for (title, links) in projects() {
        let mut row = ui::row().flex_wrap();
        for (name, url) in links.lines().filter_map(project) {
            row = row.child(
                Button::new(SharedString::from(format!("thanks-{name}")))
                    .outline()
                    .label(name)
                    .tooltip(url)
                    .accessibility_label(format!("打开 {name} 的仓库 {url}"))
                    .child(ui::icon(Glyph::ArrowUpRight).text_color(cx.theme().primary))
                    .on_click(move |_, _, cx| cx.open_url(url)),
            );
        }
        list = list.child(
            ui::column()
                .gap_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(row),
        );
    }
    #[cfg(ylmcl_closed_beta)]
    {
        let mut docs = ui::row().flex_wrap();
        for (name, body) in [
            (
                "使用说明",
                include_str!("../../../scripts/release/playtest.txt"),
            ),
            ("LICENSE", include_str!("../../../LICENSE")),
            ("NOTICE", include_str!("../../../NOTICE")),
            ("第三方组件", include_str!("../../../THIRD-PARTY.md")),
            (
                "Apache 2.0",
                include_str!("../../../LICENSES/Apache-2.0.txt"),
            ),
            (
                "ASM",
                include_str!("../../../LICENSES/ASM-BSD-3-Clause.txt"),
            ),
            (
                "Advanced Backups",
                include_str!("../../../LICENSES/AdvancedBackups-BSD-3-Clause.txt"),
            ),
        ] {
            docs = docs.child(
                Button::new(SharedString::from(format!("about-{name}")))
                    .outline()
                    .label(name)
                    .on_click(move |_, w, cx| {
                        w.open_dialog(cx, move |d, w, _| {
                            d.centered()
                                .title(name)
                                .w((w.viewport_size().width - px(44.)).min(px(720.)))
                                .child(
                                    div()
                                        .id("about-text")
                                        .overflow_y_scroll()
                                        .max_h((w.viewport_size().height - px(160.)).max(px(160.)))
                                        .text_sm()
                                        .child(
                                            body.replace(
                                                "@VERSION@",
                                                include_str!(
                                                    "../../../scripts/release/product-version.txt"
                                                )
                                                .trim(),
                                            ),
                                        ),
                                )
                        })
                    }),
            );
        }
        list = list.child(docs);
    }
    list
}

pub(super) fn button() -> Button {
    Button::new("open-thanks")
        .outline()
        .icon(ui::icon(Glyph::Heart))
        .label("开源致谢")
        .tooltip("看看我们用到了哪些开源项目")
        .on_click(|_, w, cx| {
            if w.has_active_dialog(cx) {
                return;
            }
            w.open_dialog(cx, |dlg, w, cx| {
                dlg.centered()
                    .title("开源致谢")
                    .entrance(DialogEntrance::FadeSlide)
                    .w((w.viewport_size().width - px(40.)).min(px(650.)))
                    .child(
                        div()
                            .id("thanks-list")
                            .overflow_y_scroll()
                            .max_h((w.viewport_size().height - px(154.)).max(px(175.)))
                            .px_1()
                            .pb_1()
                            .child(contents(cx)),
                    )
            });
        })
}

#[cfg(test)]
mod tests {
    use super::{project, projects};
    #[test]
    fn all_thanks_have_a_unique_repository() {
        let mut links = std::collections::BTreeSet::new();
        for (_, section) in projects() {
            for item in section.lines() {
                let (name, url) = project(item).expect("project and repository URL");
                assert!(!name.is_empty() && links.insert(url));
            }
        }
        assert!(links.contains("https://github.com/zed-industries/zed"));
        assert!(links.contains("https://github.com/Koimsurai/Arke"));
    }
}
