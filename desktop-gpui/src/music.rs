//! A player-workspace service, not a window control. Its session intent and
//! playback cursor survive when GPUI parks the launcher's window.
mod audio;
mod game;
pub(crate) mod storage;
#[cfg(test)]
mod tests;
mod view;

use crate::file_work::FileWork;
use game::Gate;
use gpui_kit::*;
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};
use storage::{Change, Changed, Config, Options, Track};
use ylmcl_app::AppService;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Idle,
    Preparing,
    Playing,
    Paused,
}

struct Playing {
    track: Track,
    token: u64,
}

enum Choose {
    Import,
    Replace(Track),
}

pub(crate) struct Music {
    data: PathBuf,
    service: Arc<AppService>,
    files: FileWork,
    config: Option<Config>,
    selected: Option<String>,
    target: Option<String>,
    volume: u8,
    player_mode: bool,
    wanted: bool,
    headless: bool,
    gate: Gate,
    rescan: bool,
    watching: BTreeSet<String>,
    supervised: bool,
    probe: Option<Task<()>>,
    probe_rev: u64,
    engine: Option<mpsc::Sender<audio::Command>>,
    allowed: Arc<AtomicBool>,
    current: Option<Playing>,
    token: u64,
    output: Output,
    working: bool,
    notice: Option<Result<String, String>>,
    controls: Option<view::Controls>,
}

pub(crate) struct Imported(storage::Update);

impl Imported {
    pub(crate) fn count(&self) -> usize {
        match self.0.changed {
            Changed::Imported(n) => n,
            _ => unreachable!("media migration only adds tracks"),
        }
    }
}

impl Music {
    #[cfg(windows)]
    pub(crate) fn busy_for_idle(&self) -> bool {
        self.working || matches!(self.output, Output::Preparing | Output::Playing)
    }

    pub(crate) fn new(data: PathBuf, service: Arc<AppService>, files: FileWork) -> Self {
        #[cfg(all(test, feature = "headless-ui"))]
        let headless = matches!(files, FileWork::Headless(_));
        #[cfg(not(all(test, feature = "headless-ui")))]
        let headless = false;
        Self {
            data,
            service,
            files,
            config: None,
            selected: None,
            target: None,
            volume: Options::default().volume,
            player_mode: false,
            wanted: false,
            headless,
            gate: Gate::Checking,
            rescan: true,
            watching: BTreeSet::new(),
            supervised: false,
            probe: None,
            probe_rev: 0,
            engine: None,
            allowed: Arc::new(AtomicBool::new(false)),
            current: None,
            token: 0,
            output: Output::Idle,
            working: false,
            notice: None,
            controls: None,
        }
    }

    pub(crate) fn player_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.player_mode == enabled {
            return;
        }
        self.player_mode = enabled;
        if enabled && self.config.is_none() {
            self.load(cx);
        }
        if enabled && self.gate == Gate::Clear {
            self.gate = Gate::Checking;
            self.rescan = true;
        }
        self.reconcile(cx);
    }

    pub(crate) fn can_migrate(&self) -> bool {
        !self.working
    }

    pub(crate) fn begin_migration(&mut self, cx: &mut Context<Self>) {
        self.working = true;
        cx.notify();
    }

    pub(crate) fn migrate(
        data: &std::path::Path,
        file: &mut std::fs::File,
        bundle: &crate::legacy_media::Bundle,
        use_options: bool,
    ) -> Result<Imported, String> {
        storage::migrate(data, file, bundle, use_options).map(Imported)
    }

    pub(crate) fn finish_migration(&mut self, result: Option<Imported>, cx: &mut Context<Self>) {
        self.working = false;
        if let Some(Imported(update)) = result {
            self.accept_library(update.config, cx);
        }
        cx.notify();
    }

    pub(crate) fn reload_after_backup(&mut self, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.working = true;
        let data = self.data.clone();
        let task = self.files.run(move || storage::read(&data));
        cx.spawn(async move |view, cx| {
            let result = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = false;
                match result {
                    Ok(config) => s.accept_library(config, cx),
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn accept_library(&mut self, config: Config, cx: &mut Context<Self>) {
        // Restore the autoplay preference for the next launcher start,
        // not the previous shell's transient play/pause intent.
        self.install_config(config);
        self.notice = None;
        self.send(audio::Command::Volume(self.volume));
        self.reconcile(cx);
    }

    pub(crate) fn session_started(&mut self, instance: &str, cx: &mut Context<Self>) {
        self.cancel_probe();
        self.watching.insert(instance.into());
        self.supervised = true;
        self.gate = Gate::Running;
        self.reconcile(cx);
    }

    pub(crate) fn session_finished(&mut self, cx: &mut Context<Self>) {
        if !self.supervised {
            return;
        }
        self.supervised = false;
        if !self.watching.is_empty() {
            self.cancel_probe();
            if self.needs_probe() {
                self.check(false, cx);
            }
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.working = true;
        let data = self.data.clone();
        let job = self.files.run(move || storage::read(&data));
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = false;
                match result {
                    Ok(config) => {
                        if s.config.is_none() {
                            s.wanted = config.options.autoplay;
                        }
                        s.volume = config.options.volume;
                        s.config = Some(config);
                        s.notice = None;
                        s.default_selection();
                        s.reconcile(cx);
                    }
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn default_selection(&mut self) {
        let Some(cfg) = &self.config else {
            return;
        };
        if self
            .selected
            .as_ref()
            .is_none_or(|id| !cfg.tracks.iter().any(|t| &t.id == id))
        {
            self.selected = cfg.tracks.first().map(|t| t.id.clone());
        }
    }

    fn active_track(&self) -> Option<&Track> {
        let id = self.selected.as_ref()?;
        self.config.as_ref()?.tracks.iter().find(|t| &t.id == id)
    }

    fn options(&self) -> Options {
        self.config.as_ref().map(|c| c.options).unwrap_or_default()
    }

    fn needs_probe(&self) -> bool {
        // The in-process supervisor already waits for this game's exit.
        // Recheck history on completion (including a lost supervisor), and
        // keep polling sessions discovered from another launcher.
        !self.supervised
            && self.player_mode
            && self.wanted
            && self.active_track().is_some()
            && self.options().pause_in_game
    }

    fn cancel_probe(&mut self) {
        self.probe_rev += 1;
        self.probe = None;
    }

    fn check(&mut self, later: bool, cx: &mut Context<Self>) {
        if self.probe.is_some() || !self.needs_probe() {
            return;
        }
        let rev = self.probe_rev;
        let service = self.service.clone();
        let tracks = self.watching.clone();
        let rescan = self.rescan;
        let files = self.files.clone();
        let timer = later.then(|| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(2))
        });
        self.probe = Some(cx.spawn(async move |view, cx| {
            if let Some(timer) = timer {
                timer.await;
            }
            let result = files
                .run(move || game::probe(&service, tracks, rescan))
                .await;
            let _ = view.update(cx, |s, cx| {
                if s.probe_rev != rev {
                    return;
                }
                s.probe = None;
                match result {
                    Ok(p) => {
                        s.gate = p.gate;
                        s.watching = p.follow;
                        s.rescan = p.rescan;
                    }
                    Err(e) => {
                        s.gate = Gate::Unknown;
                        s.notice = Some(Err(format!("无法确认游戏状态：{e}")));
                    }
                }
                s.reconcile(cx);
            });
        }));
    }

    fn worker(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.engine.is_some() || self.headless {
            return Ok(());
        }
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        self.engine = Some(audio::start(self.allowed.clone(), tx)?);
        cx.spawn(async move |view, cx| {
            while let Some(event) = rx.recv().await {
                if view.update(cx, |s, cx| s.audio_event(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }

    fn send(&mut self, command: audio::Command) {
        if self.headless {
            return;
        }
        if self
            .engine
            .as_ref()
            .is_some_and(|tx| tx.send(command).is_err())
        {
            self.engine = None;
            self.current = None;
            self.output = Output::Idle;
            self.wanted = false;
            self.notice = Some(Err("音频线程已停止；可重新点击播放。".into()));
        }
    }

    fn stop_track(&mut self) {
        if self.current.take().is_some() {
            self.send(audio::Command::Stop);
        }
        self.output = Output::Idle;
    }

    fn reconcile(&mut self, cx: &mut Context<Self>) {
        let blocked = self.options().pause_in_game && self.gate != Gate::Clear;
        let allow = self.player_mode && self.wanted && !blocked;
        let permitted_before = self.allowed.swap(allow, Ordering::AcqRel);
        if self.needs_probe() && blocked {
            self.check(self.gate != Gate::Checking, cx);
        } else if self.probe.is_some() {
            self.cancel_probe();
        }
        let track = self.active_track().cloned();
        if self
            .current
            .as_ref()
            .is_some_and(|c| Some(&c.track) != track.as_ref())
        {
            self.stop_track();
        }
        match (&self.current, track) {
            (Some(c), _) if permitted_before != allow => {
                let token = c.token;
                if self.headless {
                    self.output = if allow {
                        Output::Playing
                    } else {
                        Output::Paused
                    };
                }
                self.send(audio::Command::Refresh(token));
            }
            (None, Some(track)) if allow => match self.worker(cx) {
                Ok(()) => {
                    self.token += 1;
                    let token = self.token;
                    let path = storage::path(&self.data, &track);
                    self.current = Some(Playing { track, token });
                    self.output = if self.headless {
                        Output::Playing
                    } else {
                        Output::Preparing
                    };
                    self.send(audio::Command::Load {
                        path,
                        token,
                        volume: self.volume,
                    });
                }
                Err(e) => {
                    self.notice = Some(Err(e));
                    self.wanted = false;
                    self.allowed.store(false, Ordering::Release);
                }
            },
            _ => (),
        }
        cx.notify();
    }

    fn audio_event(&mut self, event: audio::Event, cx: &mut Context<Self>) {
        let token = match &event {
            audio::Event::Mode { token, .. }
            | audio::Event::Ended(token)
            | audio::Event::Failed(token, _) => *token,
        };
        if self.current.as_ref().is_none_or(|c| c.token != token) {
            return;
        }
        match event {
            audio::Event::Mode { playing, .. } => {
                self.output = if playing {
                    Output::Playing
                } else {
                    Output::Paused
                };
            }
            audio::Event::Ended(_) => {
                self.current = None;
                self.output = Output::Idle;
                self.next(self.wanted, cx);
            }
            audio::Event::Failed(_, e) => {
                self.send(audio::Command::Stop);
                self.current = None;
                self.output = Output::Idle;
                self.wanted = false;
                self.notice = Some(Err(e));
                self.reconcile(cx);
            }
        }
        cx.notify();
    }

    fn request_play(&mut self, wanted: bool, cx: &mut Context<Self>) {
        if wanted && !self.wanted && self.options().pause_in_game && self.gate == Gate::Clear {
            self.gate = Gate::Checking;
            self.rescan = true;
        }
        self.wanted = wanted;
        if wanted {
            self.default_selection();
            self.notice = None;
        }
        self.reconcile(cx);
    }

    pub(crate) fn wants_playback(&self) -> bool {
        self.wanted
    }

    pub(crate) fn pause_after_preferences_reset(&mut self, cx: &mut Context<Self>) {
        self.request_play(false, cx);
        cx.notify();
    }

    fn next(&mut self, wanted: bool, cx: &mut Context<Self>) {
        if let Some(cfg) = self.config.as_ref().filter(|c| !c.tracks.is_empty()) {
            let len = cfg.tracks.len();
            let index = cfg
                .tracks
                .iter()
                .position(|t| Some(&t.id) == self.selected.as_ref());
            let next = if let Some(i) = index {
                let offset = if len > 1 && cfg.options.shuffle {
                    let bits = uuid::Uuid::new_v4().as_u128() as usize;
                    1 + bits % (len - 1)
                } else {
                    1
                };
                (i + offset) % len
            } else {
                0
            };
            self.selected = Some(cfg.tracks[next].id.clone());
        }
        self.request_play(wanted, cx);
    }

    pub(crate) fn receive(&mut self,paths:Vec<PathBuf>,cx:&mut Context<Self>)->bool{
        if self.working||self.config.is_none(){return false}
        self.change(Change::Collect(paths),cx);
        true
    }
    fn choose(&mut self, action: Choose, cx: &mut Context<Self>) {
        if self.working || self.config.is_none() {
            return;
        }
        self.working = true;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: matches!(action, Choose::Import),
            prompt: Some("选择本地音乐文件".into()),
        });
        cx.spawn(async move |view, cx| {
            let result = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = view.update(cx, |s, cx| {
                s.working = false;
                match result {
                    Ok(Some(paths)) if !paths.is_empty() => s.change(
                        match action {
                            Choose::Import => Change::Collect(paths),
                            Choose::Replace(track) => Change::Replace(track.id, paths[0].clone()),
                        },
                        cx,
                    ),
                    Ok(_) => (),
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn change(&mut self, change: Change, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let Some(expected) = self.config.clone() else {
            return;
        };
        self.working = true;
        self.notice = None;
        let data = self.data.clone();
        let job = self
            .files
            .run(move || storage::change(&data, expected, change));
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = false;
                match result {
                    Ok(updated) => {
                        s.notice = match updated.warning {
                            Some(e) => Some(Err(e)),
                            None => match updated.changed {
                                Changed::Imported(n) => Some(Ok(format!("已加入 {n} 首音乐。"))),
                                Changed::Replaced => Some(Ok("已重新关联音乐副本。".into())),
                                Changed::Removed => {
                                    Some(Ok("已移除音乐副本；原文件未改动。".into()))
                                }
                                Changed::Options => None,
                            },
                        };
                        s.install_config(updated.config);
                    }
                    Err(e) => {
                        s.notice = Some(Err(e));
                        s.volume = s.options().volume;
                    }
                }
                s.send(audio::Command::Volume(s.volume));
                s.reconcile(cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn install_config(&mut self, config: Config) {
        if !self.options().pause_in_game && config.options.pause_in_game {
            self.gate = Gate::Checking;
            self.rescan = true;
            self.cancel_probe();
        }
        self.volume = config.options.volume;
        self.config = Some(config);
        self.default_selection();
    }
}
