//! The UI owns one launch at a time. Selection and navigation are independent
//! of its immutable target. Progress cannot turn a finished attempt back on.
use crate::launch_java::Missing;
use ylmcl_contract::LaunchStage;

#[derive(Default)]
pub(super) struct Launch {
    phase: Phase,
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Active {
        attempt: Attempt,
        stage: Option<LaunchStage>,
        waiting_secs: u64,
        message: String,
    },
    MissingJava(Box<Missing>),
    Finished {
        attempt: Attempt,
        message: String,
    },
}

struct Attempt {
    game: String,
    id: String,
}

impl Launch {
    pub(super) fn begin(&mut self, game: String, id: String) -> bool {
        if self.active() {
            return false;
        }
        self.phase = Phase::Active {
            attempt: Attempt { game, id },
            stage: None,
            waiting_secs: 0,
            message: "正在准备启动…".into(),
        };
        true
    }

    pub(super) fn active(&self) -> bool {
        matches!(self.phase, Phase::Active { .. })
    }

    pub(super) fn missing(&self) -> Option<&Missing> {
        match &self.phase {
            Phase::MissingJava(m) => Some(m),
            _ => None,
        }
    }

    pub(super) fn game(&self) -> Option<&String> {
        match &self.phase {
            Phase::Idle => None,
            Phase::Active { attempt, .. } | Phase::Finished { attempt, .. } => Some(&attempt.game),
            Phase::MissingJava(m) => Some(&m.intent.instance),
        }
    }

    pub(super) fn attempt(&self) -> Option<&String> {
        match &self.phase {
            Phase::Idle => None,
            Phase::Active { attempt, .. } | Phase::Finished { attempt, .. } => Some(&attempt.id),
            Phase::MissingJava(m) => Some(&m.intent.attempt),
        }
    }

    pub(super) fn message(&self) -> &str {
        match &self.phase {
            Phase::Idle => "",
            Phase::Active { message, .. } | Phase::Finished { message, .. } => message,
            Phase::MissingJava(m) => &m.message,
        }
    }

    pub(super) fn stage(&self) -> Option<LaunchStage> {
        match &self.phase {
            Phase::Active { stage, .. } => *stage,
            _ => None,
        }
    }

    pub(super) fn waiting_secs(&self) -> u64 {
        match &self.phase {
            Phase::Active { waiting_secs, .. } => *waiting_secs,
            _ => 0,
        }
    }

    pub(super) fn wait(&mut self, seconds: u64) {
        if let Phase::Active { waiting_secs, .. } = &mut self.phase {
            *waiting_secs = seconds;
        }
    }

    pub(super) fn progress(&mut self, next: LaunchStage) {
        if let Phase::Active { stage, message, .. } = &mut self.phase {
            *stage = Some(next);
            *message = stage_label(next).into();
        }
    }

    pub(super) fn status(&mut self, text: String) {
        if let Phase::Active { message, .. } = &mut self.phase {
            *message = text;
        }
    }

    pub(super) fn require_java(&mut self, missing: Box<Missing>) -> bool {
        if !self.active()
            || self.game() != Some(&missing.intent.instance)
            || self.attempt() != Some(&missing.intent.attempt)
        {
            return false;
        }
        self.phase = Phase::MissingJava(missing);
        true
    }

    pub(super) fn finish(&mut self, message: String) {
        if self.active()
            && let Phase::Active { attempt, .. } = std::mem::take(&mut self.phase)
        {
            self.phase = Phase::Finished { attempt, message };
        }
    }
}

pub(super) fn stage_label(stage: LaunchStage) -> &'static str {
    use LaunchStage::*;
    match stage {
        CheckingIdentity => "正在核对启动身份",
        ResolvingVersion => "正在解析游戏版本",
        SelectingJava => "正在选择 Java",
        DownloadingJava => "正在下载 Java",
        PreparingFiles => "正在准备游戏文件",
        RunningPreLaunchCommand => "正在运行启动前命令",
        StartingProcess => "正在启动游戏进程",
        WaitingForWindow => "正在等待游戏窗口",
        WindowSlow => "游戏仍在加载，等待窗口出现",
        WindowReady => "游戏窗口已出现",
        ExitedBeforeWindow => "游戏窗口出现前进程已退出",
        WindowDetectionUnavailable => "当前平台无法确认游戏窗口",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_status_does_not_replace_the_result_or_change_the_game() {
        let mut state = Launch::default();
        assert!(state.begin("one".into(), "attempt-a".into()));
        state.progress(LaunchStage::SelectingJava);
        state.wait(18);
        assert!(!state.begin("other".into(), "attempt-b".into()));
        assert_eq!(state.attempt().map(String::as_str), Some("attempt-a"));
        state.finish("closed".into());
        state.status("late".into());
        state.wait(19);
        state.progress(LaunchStage::WindowReady);
        state.finish("second result".into());
        assert_eq!(state.message(), "closed");
        assert_eq!(state.stage(), None);
        assert_eq!(state.waiting_secs(), 0);
        assert!(state.begin("two".into(), "attempt-c".into()));
        assert_eq!(state.game().map(String::as_str), Some("two"));
        assert_eq!(state.waiting_secs(), 0);
    }
}
