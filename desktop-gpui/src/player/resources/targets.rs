//! The existence of candidates is independent of the player's choice.
use super::*;
use gpui_kit::base::TestSupportExt as _;

pub(super) fn choice(row: &Row) -> Choice {
    Choice::new(
        &row.instance.id,
        row.display_name(),
        super::super::subtitle(&row.instance),
    )
}

/// An explicit origin never falls back to a different game. For a global
/// visit a unique match is useful, but a list position carries no intent.
pub(super) fn initial(
    options: &[Choice],
    scope: Option<&str>,
    current: Option<&str>,
) -> Option<String> {
    let preferred = scope.or(current);
    options
        .iter()
        .find(|item| Some(item.value.as_str()) == preferred)
        .or_else(|| {
            if scope.is_none() && options.len() == 1 {
                options.first()
            } else {
                None
            }
        })
        .map(|item| item.value.clone())
}

fn requirement(cat: Cat, game: &str, loaders: &[String]) -> String {
    if cat != Cat::Mod {
        return format!("Minecraft {game}");
    }
    let names = loaders
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|name| match name.as_str() {
            "neoforge" => "NeoForge",
            "forge" => "Forge",
            "fabric" => "Fabric",
            "quilt" => "Quilt",
            v => v,
        })
        .collect::<Vec<_>>();
    if names.is_empty() {
        format!("Minecraft {game}，文件未标明可用的模组加载器")
    } else {
        format!("Minecraft {game} 和 {}", names.join(" 或 "))
    }
}

impl Resources {
    pub(super) fn game_label(&self, id: &str, cx: &App) -> Option<String> {
        self.owner
            .read_with(cx, |d, _| {
                let row = d
                    .shelf
                    .as_ref()?
                    .rows
                    .iter()
                    .find(|r| r.instance.id == id)?;
                Some(format!(
                    "{} · {}",
                    row.display_name(),
                    super::super::subtitle(&row.instance)
                ))
            })
            .ok()
            .flatten()
    }

    /// Only run when opening this confirmation or on a real shelf update.
    /// A stale choice can be cleared, never silently replaced.
    pub(super) fn sync_targets(&mut self, first: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.targets_dirty = false;
        if self.category == Cat::Modpack {
            self.target_id = None;
            return;
        }
        let (Some(file), Some(game)) = (&self.chosen, self.game_id.as_deref()) else {
            return;
        };
        let (options, current) = self
            .owner
            .read_with(cx, |d, _| {
                let shelf = d.shelf.as_ref();
                let options = shelf
                    .into_iter()
                    .flat_map(|s| s.rows.iter())
                    .filter(|row| detail::compatible(&row.instance, self.category, game, file))
                    .map(choice)
                    .collect::<Vec<_>>();
                (options, shelf.and_then(|s| s.selected.clone()))
            })
            .unwrap_or_default();
        let selected = if first {
            initial(
                &options,
                self.scope.as_ref().map(|r| r.instance.id.as_str()),
                current.as_deref(),
            )
        } else {
            self.target_id
                .clone()
                .filter(|id| options.iter().any(|o| &o.value == id))
        };
        let changed = selected != self.target_id;
        self.target_id = selected;
        picker::sync(
            &self.install_fields().destination,
            options,
            self.target_id.as_ref(),
            w,
            cx,
        );
        if changed && !first {
            self.read_worlds(cx);
        }
    }

    pub(super) fn destination(&self, file: &ResourceFile, cx: &Context<Self>) -> Div {
        let fields = self.install_fields();
        let count = fields.destination.read(cx).option_count(cx);
        let need = requirement(
            self.category,
            self.game_id.as_deref().unwrap_or(""),
            &file.loaders,
        );
        let mut body = ui::column().gap_2().child(
            ui::row()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("安装到"))
                .child(ui::explain(
                    "install-target-guide",
                    "安装目标",
                    "这里列出已安装且符合文件版本要求的游戏。",
                    "数据包只写入所选世界。其他资源按游戏目录和隔离设置安装。",
                    cx,
                )),
        );
        if count == 0 {
            let who = self.scope.as_ref().map_or_else(
                || "还没有适合这个文件的游戏。".to_owned(),
                |r| format!("「{}」不适合这个文件，其他游戏也未匹配。", r.display_name()),
            );
            body = body.child(ui::message(format!("{who}需要 {need}。"), false, cx));
            if self.category == Cat::Mod && file.loaders.is_empty() {
                return body.child(ui::note("请返回选择标明加载器的发行版。", cx));
            }
            return body.child(
                div().child(
                    Button::new("get-compatible-instance")
                        .outline()
                        .label("前往下载游戏")
                        .tooltip("可以选择游戏版本和加载器。下载完成后返回此项目，再选文件。")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.navigate(w, cx, |d, w, cx| {
                                w.close_dialog(cx);
                                d.open_catalog(w, cx);
                            });
                        })),
                ),
            );
        }
        let alt = self
            .scope
            .as_ref()
            .filter(|r| self.target_id.as_ref() != Some(&r.instance.id));
        if self.target_id.is_none() {
            let note = alt.map_or_else(
                || format!("有 {count} 份游戏可安装，请选择一份。"),
                |r| {
                    format!(
                        "原目标「{}」当前不适用。此文件需要 {need}。可返回换文件，或另选游戏。",
                        r.display_name()
                    )
                },
            );
            body = body.child(
                div()
                    .id("choose-install-target")
                    .role(Role::Status)
                    .test_support()
                    .aria_label(note.clone())
                    .child(ui::note(note, cx)),
            );
        }
        body = body.child(
            div().h(px(36.)).child(
                Field::new(&fields.destination)
                    .accessibility_label("目标实例")
                    .placeholder(if alt.is_some() {
                        "改装到其他游戏…"
                    } else {
                        "选择游戏…"
                    })
                    .disabled(self.installing),
            ),
        );
        if let Some(item) = fields.destination.read(cx).selected()
            && self.target_id.as_ref() == Some(&item.value)
        {
            let hint = if alt.is_some() {
                format!("已改选其他游戏 · {}", item.detail)
            } else {
                item.detail.clone()
            };
            body = body.child(
                div()
                    .id("selected-resource-game")
                    .role(Role::Status)
                    .test_support()
                    .aria_label(format!("{} · {hint}", item.label))
                    .child(ui::note(hint, cx)),
            );
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::{Cat, Choice, initial, requirement};
    #[test]
    fn a_missing_origin_requires_consent_even_for_a_single_alternative() {
        let opts = [Choice::new("b", "游戏", ""), Choice::new("c", "游戏", "")];
        assert_eq!(initial(&[], None, Some("b")), None);
        assert_eq!(initial(&opts, None, Some("a")), None);
        assert_eq!(initial(&opts, None, None), None);
        assert_eq!(initial(&opts[..1], None, Some("a")).as_deref(), Some("b"));
        assert_eq!(initial(&opts, Some("c"), Some("b")).as_deref(), Some("c"));
        assert_eq!(initial(&opts[..1], Some("a"), Some("b")), None);
        assert_eq!(initial(&opts, None, Some("c")).as_deref(), Some("c"));
    }
    #[test]
    fn loader_instructions_are_specific_to_mods() {
        assert!(requirement(Cat::Mod, "1.21.1", &["fabric".into()]).contains("Fabric"));
        assert_eq!(
            requirement(Cat::ResourcePack, "1.21.1", &["fabric".into()]),
            "Minecraft 1.21.1"
        );
    }
}
