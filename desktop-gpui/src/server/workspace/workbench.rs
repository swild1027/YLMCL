use super::*;
use gpui_kit::component::input::TextareaState;

pub(in crate::server) const DEFAULT_OVERVIEW: [&str; 3] =
    ["showWorlds", "showBackups", "showMaintenance"];

pub(super) struct ShortcutDraft {
    baseline: Vec<String>,
    text: String,
}

pub(in crate::server) struct ShortcutEditor {
    pub server: String,
    pub baseline: Vec<String>,
    pub input: Entity<TextareaState>,
}

pub(in crate::server) fn parse_shortcuts(text: &str) -> Result<Vec<String>, &'static str> {
    let mut commands = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if commands.len() == 16 {
            return Err("最多保存 16 条快捷命令。");
        }
        if line.len() > 256 || line.chars().any(char::is_control) {
            return Err("每条命令须为 256 字节以内的单行文字，不能含制表符等控制字符。");
        }
        commands.push(line.to_owned());
    }
    Ok(commands)
}

impl Workspace {
    pub(in crate::server) fn load_shortcut_editor(&mut self, cx: &mut Context<Self>) {
        if self.tab != Tab::Preferences {
            return;
        }
        let (Some(server), Some(info)) = (&self.selected, &self.details) else {
            return;
        };
        let id = server.clone();
        let commands = info.commands.clone();
        self.with_window(cx, move |s, w, cx| {
            if s.tab == Tab::Preferences
                && s.selected.as_ref() == Some(&id)
                && s.details.as_ref().is_some_and(|i| i.commands == commands)
            {
                s.sync_shortcut_editor(id, commands, w, cx);
            }
        });
    }

    fn sync_shortcut_editor(
        &mut self,
        server: String,
        commands: Vec<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (field, draft) = match self.command_shortcuts.take() {
            Some(editor) if editor.server == server => {
                let dirty = editor.input.read(cx).value().as_str() != editor.baseline.join("\n");
                if dirty || editor.baseline == commands {
                    self.command_shortcuts = Some(editor);
                    return;
                }
                (editor.input, None)
            }
            Some(editor) => {
                let text = editor.input.read(cx).value().to_string();
                if text != editor.baseline.join("\n") {
                    self.parked_shortcuts.insert(
                        editor.server,
                        ShortcutDraft {
                            baseline: editor.baseline,
                            text,
                        },
                    );
                }
                (editor.input, self.parked_shortcuts.remove(&server))
            }
            None => {
                let field = cx.new(|cx| TextareaState::new(w, cx).rows(4));
                cx.subscribe(&field, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
                .detach();
                (field, self.parked_shortcuts.remove(&server))
            }
        };
        let (baseline, text) = draft.map_or_else(
            || (commands.clone(), commands.join("\n")),
            |draft| (draft.baseline, draft.text),
        );
        field.update(cx, |input, cx| input.set_value(text, w, cx));
        self.command_shortcuts = Some(ShortcutEditor {
            server,
            baseline,
            input: field,
        });
        cx.notify();
    }

    pub(in crate::server) fn discard_shortcuts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.writing || self.tab != Tab::Preferences {
            return;
        }
        let (Some(editor), Some(info)) = (&mut self.command_shortcuts, &self.details) else {
            return;
        };
        if self.selected.as_ref() != Some(&editor.server) {
            return;
        }
        editor.baseline = info.commands.clone();
        editor.input.update(cx, |input, cx| {
            input.set_value(info.commands.join("\n"), w, cx)
        });
        cx.notify();
    }

    pub(in crate::server) fn save_shortcuts(&mut self, cx: &mut Context<Self>) {
        if self.tab != Tab::Preferences || self.writing {
            return;
        }
        let (Some(editor), Some(info)) = (&self.command_shortcuts, &self.details) else {
            return;
        };
        if self.selected.as_ref() != Some(&editor.server) || info.commands != editor.baseline {
            return;
        }
        let commands = match parse_shortcuts(&editor.input.read(cx).value()) {
            Ok(commands) => commands,
            Err(error) => {
                self.notice = Some(Err(error.into()));
                cx.notify();
                return;
            }
        };
        let baseline = editor.baseline.clone();
        let id = editor.server.clone();
        if !self.begin_write(cx) {
            return;
        }
        let data = self.data.clone();
        let next = commands.clone();
        let target = id.clone();
        let work = self.runtime.spawn_blocking(move || {
            let mut prefs: Value = rpc(&data, &target, "preferences")?;
            if prefs["commands"] != json!(baseline) {
                return Err("快捷命令已在别处更改，请核对已保存内容。".into());
            }
            prefs["commands"] = json!(next);
            request(&data, json!({"op":"savePreferences","id":target,"preferences":prefs,"expectedCommands":baseline})).map(drop)
        });
        cx.spawn(async move |view, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if result.is_ok() {
                    s.with_window(cx, move |s, w, cx| {
                        if s.selected.as_ref() == Some(&id)
                            && let Some(editor) = &mut s.command_shortcuts
                            && editor.server == id
                        {
                            editor.baseline = commands.clone();
                            editor.input.update(cx, |input, cx| {
                                input.set_value(commands.join("\n"), w, cx)
                            });
                            cx.notify();
                        }
                    });
                }
                s.finish(result, "快捷命令已保存。", true, cx);
            });
        })
        .detach();
    }

    pub(in crate::server) fn reset_overview_display(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self
            .selected_row()
            .filter(|r| r.provider.is_none())
            .map(|r| r.id.clone())
        else {
            return;
        };
        if self.tab != Tab::Preferences || !self.begin_write(cx) {
            return;
        }
        let data = self.data.clone();
        let work = self.runtime.spawn_blocking(move || {
            let mut prefs: Value = rpc(&data, &id, "preferences")?;
            for key in DEFAULT_OVERVIEW { prefs[key] = true.into(); }
            prefs["order"] = json!(DEFAULT_OVERVIEW);
            request(&data, json!({"op":"savePreferences","id":id,"preferences":prefs,"resetOverviewDisplay":true})).map(drop)
        });
        cx.spawn(async move |view, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            // The order and switches already show the result. Avoid moving
            // the controls under the pointer to announce the same change.
            let _ = view.update(cx, |s, cx| s.finish(result, "", true, cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::parse_shortcuts;

    #[test]
    fn shortcut_editor_accepts_legacy_commands_but_keeps_one_command_per_line() {
        assert_eq!(
            parse_shortcuts("  list\r\n\r\n tellraw @a a|b ").unwrap(),
            ["list", "tellraw @a a|b"]
        );
        assert!(parse_shortcuts(&"say x\n".repeat(17)).is_err());
        assert!(parse_shortcuts("list\tserver").is_err());
        assert!(parse_shortcuts(&"试".repeat(86)).is_err());
        assert!(parse_shortcuts("  \n ").unwrap().is_empty());
    }
}
