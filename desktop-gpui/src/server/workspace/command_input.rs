use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy)]
enum Direction {
    Older,
    Newer,
}

struct Browse {
    server: String,
    index: usize,
    draft: String,
}

#[derive(Default)]
pub(super) struct CommandHistory {
    confirmed: HashMap<String, VecDeque<String>>,
    browse: Option<Browse>,
}

impl CommandHistory {
    pub(super) fn acknowledge(&mut self, server: &str, cmd: String) {
        let recent = self.confirmed.entry(server.to_owned()).or_default();
        if recent.back() != Some(&cmd) {
            recent.push_back(cmd);
            if recent.len() > 50 {
                recent.pop_front();
            }
        }
        self.finish_browse();
    }

    pub(super) fn finish_browse(&mut self) {
        self.browse = None;
    }

    fn step(&mut self, server: &str, current: &str, direction: Direction) -> Option<String> {
        let lines = self.confirmed.get(server)?;
        let existing = self.browse.take().filter(|state| {
            state.server == server && lines.get(state.index).is_some_and(|line| line == current)
        });
        let mut state = match (existing, direction) {
            (Some(state), _) => state,
            (None, Direction::Older) => Browse {
                server: server.to_owned(),
                index: lines.len(),
                draft: current.to_owned(),
            },
            (None, Direction::Newer) => return None,
        };
        match direction {
            Direction::Older => state.index = state.index.saturating_sub(1),
            Direction::Newer => state.index += 1,
        }
        if state.index == lines.len() {
            return Some(state.draft);
        }
        let next = lines.get(state.index)?.clone();
        self.browse = Some(state);
        Some(next)
    }
}

impl Workspace {
    pub(in crate::server) fn can_use_command_input(&self) -> bool {
        self.active
            && self.tab == Tab::Terminal
            && !self.writing
            && self.status.as_ref().is_some_and(|s| s.state == "running")
    }

    pub(in crate::server) fn insert_shortcut(
        &mut self,
        line: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_use_command_input()
            || !self
                .details
                .as_ref()
                .is_some_and(|i| i.commands.iter().any(|cmd| cmd == line))
        {
            return;
        }
        self.command_history.finish_browse();
        self.command
            .update(cx, |input, cx| input.set_value(line.to_owned(), w, cx));
        self.command.read(cx).focus_handle(cx).focus(w, cx);
    }

    pub(in crate::server) fn recall_command(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_use_command_input() || event.keystroke.modifiers.modified() {
            return;
        }
        let direction = match event.keystroke.key.as_str() {
            "up" => Direction::Older,
            "down" => Direction::Newer,
            _ => return,
        };
        let Some(server) = self.selected.as_deref() else {
            return;
        };
        let input = self.command.read(cx);
        if input.is_composing() || !input.focus_handle(cx).is_focused(w) {
            return;
        }
        if let Some(text) = self.command_history.step(server, &input.value(), direction) {
            self.command
                .update(cx, |input, cx| input.set_value(text, w, cx));
            cx.stop_propagation();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CommandHistory, Direction::*};

    #[test]
    fn terminal_history_is_scoped_and_restores_a_draft_without_sending_it() {
        let mut h = CommandHistory::default();
        h.acknowledge("a", "list".into());
        h.acknowledge("a", "save-all".into());
        h.acknowledge("a", "save-all".into());
        h.acknowledge("b", "say b".into());
        assert_eq!(h.step("a", "unsent", Older).as_deref(), Some("save-all"));
        assert_eq!(h.step("a", "save-all", Older).as_deref(), Some("list"));
        assert_eq!(h.step("a", "list", Newer).as_deref(), Some("save-all"));
        assert_eq!(h.step("a", "save-all", Newer).as_deref(), Some("unsent"));
        assert_eq!(h.step("b", "draft b", Older).as_deref(), Some("say b"));
        assert_eq!(h.step("b", "changed", Newer), None);
        for i in 0..54 {
            h.acknowledge("bounded", i.to_string());
        }
        assert_eq!(h.confirmed["bounded"].len(), 50);
        assert_eq!(
            h.confirmed["bounded"].front().map(String::as_str),
            Some("4")
        );
    }
}
