//! Opt-in development driver. It starts the real shell on a disposable profile.
mod agent;
mod fixture;
mod game_search;
mod operator;
mod motion;
mod native;

use super::{Desktop, Page, Workbench, art};
use gpui_kit::{component::WindowExt as _, test::TestWindowExt as _, *};
use image::{
    ImageEncoder as _, RgbaImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::Serialize;
use std::{
    cell::RefCell,
    ffi::OsString,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn IsWindowVisible(hwnd: isize) -> i32;
}

fn check_hidden(window: &Window) -> Result<()> {
    let raw = HasWindowHandle::window_handle(window)?;
    let RawWindowHandle::Win32(native) = raw.as_raw() else {
        return Err(io::Error::other("Expected a Windows replay window").into());
    };
    let mut pid = 0;
    // We only check whether our own process is foreground. No global input or desktop capture.
    let visible = unsafe { IsWindowVisible(native.hwnd.get()) != 0 };
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    if visible || pid == std::process::id() {
        return Err(io::Error::other("A replay window became visible or foreground").into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Scene {
    Player,
    Operator,
    OperatorMotion,
    AgentPlayer,
    AgentOperator,
}

impl Scene {
    fn name(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Operator => "operator",
            Self::OperatorMotion => "operator-motion",
            Self::AgentPlayer => "agent-player",
            Self::AgentOperator => "agent-operator",
        }
    }
}

struct Args {
    scene: Scene,
    output: PathBuf,
    capture: bool,
}

impl Args {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self> {
        let usage = || {
            io::Error::other(
                "Usage: ylmcl-gpui --ui-replay <player|operator|operator-motion|agent-player|agent-operator> <new output directory> [--check]",
            )
        };
        let scene = match args.next().as_deref().and_then(|a| a.to_str()) {
            Some("player") => Scene::Player,
            Some("operator") => Scene::Operator,
            Some("operator-motion") => Scene::OperatorMotion,
            Some("agent-player") => Scene::AgentPlayer,
            Some("agent-operator") => Scene::AgentOperator,
            _ => return Err(usage().into()),
        };
        let output = PathBuf::from(args.next().ok_or_else(usage)?);
        let capture = match args.next().as_deref() {
            None => true,
            Some(flag) if flag == std::ffi::OsStr::new("--check") => false,
            _ => return Err(usage().into()),
        };
        if args.next().is_some()
            || (!capture
                && matches!(
                    scene,
                    Scene::OperatorMotion | Scene::AgentPlayer | Scene::AgentOperator
                ))
        {
            return Err(usage().into());
        }
        Ok(Self {
            scene,
            output,
            capture,
        })
    }
}

type Frame = (&'static str, RgbaImage);

struct Driver {
    window: AnyWindowHandle,
    desktop: Entity<Desktop>,
    started: Instant,
    capture: bool,
    steps: Vec<Step>,
    frames: Vec<Frame>,
    motion_analysis: Option<motion::Analysis>,
}

#[derive(Serialize)]
struct Step {
    name: &'static str,
    elapsed_ms: u128,
    image: Option<String>,
    from_action_ms: Option<u128>,
    readback_ms: Option<u128>,
    dimensions: Option<(u32, u32)>,
    motion: Option<motion::Sample>,
}

impl Driver {
    fn update<T>(
        &self,
        cx: &mut AsyncApp,
        f: impl FnOnce(&mut Window, &mut App) -> Result<T>,
    ) -> Result<T> {
        cx.update_window(self.window, |_, window, cx| {
            check_hidden(window)?;
            let result = f(window, cx)?;
            check_hidden(window)?;
            Ok(result)
        })?
    }

    fn click(&self, cx: &mut AsyncApp, id: &str) -> Result<()> {
        let id = SharedString::from(id.to_owned());
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            let el = window
                .try_find(id.clone())
                .filter(|element| element.visible());
            if el.is_none() {
                return Err(io::Error::other(format!("Control is not visible: {id}")).into());
            }
            window.click(id, cx);
            Ok(())
        })
    }

    fn press(&self, cx: &mut AsyncApp, key: &str) -> Result<()> {
        self.update(cx, |window, cx| {
            window.press(key, cx);
            Ok(())
        })
    }

    async fn wait(
        &self,
        cx: &mut AsyncApp,
        description: &str,
        mut ready: impl FnMut(&Entity<Desktop>, &mut Window, &mut App) -> bool,
    ) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if self.update(cx, |w, cx| {
                w.render_frame(cx);
                Ok(ready(&self.desktop, w, cx))
            })? {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(
                    io::Error::other(format!("Timed out waiting for {description}")).into(),
                );
            }
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
        }
    }

    async fn visible(&self, cx: &mut AsyncApp, id: &str) -> Result<()> {
        let stable = SharedString::from(id.to_owned());
        self.wait(cx, id, |_, w, _| {
            w.try_find(stable.clone()).is_some_and(|e| e.visible())
        })
        .await
    }

    async fn page(&self, cx: &mut AsyncApp, page: Page, label: &str) -> Result<()> {
        self.wait(cx, label, |desktop, _, cx| desktop.read(cx).page == page)
            .await
    }

    fn checkpoint(&mut self, cx: &mut AsyncApp, name: &'static str) -> Result<()> {
        self.record(cx, name, None)
    }
    fn record(
        &mut self,
        cx: &mut AsyncApp,
        name: &'static str,
        action_at: Option<Instant>,
    ) -> Result<()> {
        self.capture_step(cx, name, action_at, None)
    }
    fn record_probe(
        &mut self,
        cx: &mut AsyncApp,
        name: &'static str,
        at: Instant,
        probe: motion::Probe,
    ) -> Result<()> {
        self.capture_step(cx, name, Some(at), Some(probe))
    }

    fn capture_step(
        &mut self,
        cx: &mut AsyncApp,
        name: &'static str,
        action_at: Option<Instant>,
        probe: Option<motion::Probe>,
    ) -> Result<()> {
        let elapsed_ms = self.started.elapsed().as_millis();
        let mut motion = None;
        let mut from_action_ms = action_at.map(|start| start.elapsed().as_millis());
        let captured = if self.capture {
            let (image, drawn_at, readback_ms, anchor) = self.update(cx, |w, cx| {
                w.render_frame(cx);
                let anchor = probe
                    .and_then(|_| w.try_find("activate-suite"))
                    .map(|el| el.bounds().scale(w.scale_factor()).origin.x.0);
                let start = Instant::now();
                let image = w.render_to_image()?;
                Ok((image, start, start.elapsed().as_millis(), anchor))
            })?;
            if image.width() < 100
                || image.height() < 100
                || image.pixels().all(|p| p == image.get_pixel(0, 0))
            {
                return Err(io::Error::other(format!("Empty pixels at {name}")).into());
            }
            if probe.is_none() && self.frames.last().is_some_and(|(_, last)| last == &image) {
                return Err(io::Error::other(format!("No visible change at {name}")).into());
            }
            from_action_ms = action_at.map(|start| (drawn_at - start).as_millis());
            if let Some((probe, start)) = probe.zip(action_at) {
                motion = Some(motion::Sample {
                    phase: probe.phase,
                    target_ms: probe.target_ms,
                    actual_ms: (drawn_at - start).as_secs_f64() * 1000.0,
                    anchor_left_px: anchor,
                    backdrop_luma: motion::backdrop_luma(&image),
                });
            }
            let dims = image.dimensions();
            self.frames.push((name, image));
            (Some(format!("{name}.png")), Some(readback_ms), Some(dims))
        } else {
            (None, None, None)
        };
        self.steps.push(Step {
            name,
            elapsed_ms,
            image: captured.0,
            from_action_ms,
            readback_ms: captured.1,
            dimensions: captured.2,
            motion,
        });
        Ok(())
    }

    async fn wait_for_home_art(&self, cx: &mut AsyncApp) -> Result<()> {
        if !self.capture {
            return Ok(());
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let drawn = self.update(cx, |w, cx| {
                w.render_frame(cx);
                let Some(hero) = w.try_find("home-hero-art").filter(|el| el.visible()) else {
                    return Ok(false);
                };
                // The same-scene thumbnail also has many colours. Require
                // the regular decode now, before testing the painted pixels.
                let sky = self.desktop.read(cx).home_scene.read(cx).current_valley();
                if sky.is_some_and(|image| !image.prime_decode(cx)) {
                    return Ok(false);
                }
                let bounds = hero.bounds().scale(w.scale_factor());
                let image = w.render_to_image()?;
                // This fixture uses the photographic default valley. A blank
                // placeholder (including its dim layer) cannot pass this test.
                let colors: std::collections::HashSet<_> = (1..=5)
                    .flat_map(|row| (1..=8).map(move |column| (row, column)))
                    .filter_map(|(row, column)| {
                        let x = bounds.origin.x.0 + bounds.size.width.0 * column as f32 / 9.0;
                        let y = bounds.origin.y.0 + bounds.size.height.0 * row as f32 / 6.0;
                        image.get_pixel_checked(x as u32, y as u32).map(|p| p.0)
                    })
                    .collect();
                Ok(colors.len() >= 12)
            })?;
            if drawn {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(io::Error::other(
                    "The default home artwork did not appear in the rendered pixels",
                )
                .into());
            }
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
        }
    }

    async fn player(&mut self, cx: &mut AsyncApp, task: &str) -> Result<()> {
        self.wait(cx, "player shelf", |d, _, cx| {
            d.read(cx).shelf.is_some() && !d.read(cx).home_selection.is_reading()
        })
        .await?;
        self.wait_for_home_art(cx).await?;
        self.checkpoint(cx, "01-home")?;
        self.click(cx, "instance-library")?;
        self.page(cx, Page::Library, "instance library").await?;
        self.checkpoint(cx, "02-library")?;
        self.click(cx, "game-catalog")?;
        self.page(cx, Page::Catalog, "download catalog").await?;
        self.visible(cx, "latest:1.21.1").await?;
        self.checkpoint(cx, "03-download-catalog")?;
        self.click(cx, "center-jobs")?;
        self.page(cx, Page::Transfers, "download tasks").await?;
        let task = format!("task-{task}");
        self.visible(cx, &task).await?;
        self.checkpoint(cx, "04-download-tasks")?;
        self.click(cx, &task)?;
        // This button requires the selected task's detail data, not just its route.
        self.visible(cx, "remove-record").await?;
        self.checkpoint(cx, "05-task-detail")?;
        self.click(cx, "back-to-tasks")?;
        self.visible(cx, &task).await?;
        self.checkpoint(cx, "06-tasks-restored")?;
        self.click(cx, "game-tools")?;
        self.visible(cx, "java").await?;
        self.click(cx, "java")?;
        self.page(cx, Page::Java, "Java environment").await?;
        self.visible(cx, "add-java").await?;
        self.checkpoint(cx, "07-java")?;
        self.click(cx, "game-tools")?;
        self.visible(cx, "diagnostics").await?;
        self.click(cx, "diagnostics")?;
        self.page(cx, Page::Diagnostics, "diagnostics").await?;
        self.checkpoint(cx, "08-diagnostics")?;
        self.click(cx, "window-preferences")?;
        self.page(cx, Page::Settings, "settings").await?;
        self.checkpoint(cx, "09-settings")?;
        self.click(cx, "player")?;
        self.page(cx, Page::Player, "back at launcher home").await?;
        self.wait(cx, "settled player shelf", |d, _, cx| {
            d.read(cx).shelf.is_some() && !d.read(cx).home_selection.is_reading()
        })
        .await?;
        self.wait_for_home_art(cx).await?;
        self.checkpoint(cx, "10-home-restored")
    }

    async fn operator(&mut self, cx: &mut AsyncApp) -> Result<()> {
        self.page(cx, Page::Operator, "operator workspace").await?;
        self.visible(cx, "suite-package").await?;
        self.checkpoint(cx, "01-operator")?;
        let clicked = Instant::now();
        self.open_modules(cx).await?;
        if self.capture {
            if let Some(wait) =
                (clicked + Duration::from_millis(45)).checked_duration_since(Instant::now())
            {
                cx.background_executor().timer(wait).await;
            }
            self.record(cx, "02-modules-entry", Some(clicked))?;
            self.close_modules(cx).await?;
            // Retake without a prior readback so the settled checkpoint has its
            // own timing. Do not treat the two PNGs as a continuous recording.
            self.open_modules(cx).await?;
            cx.background_executor()
                .timer(Duration::from_millis(170))
                .await;
        }
        self.checkpoint(cx, "03-modules-open")?;
        self.close_modules(cx).await?;
        self.checkpoint(cx, "04-operator-restored")?;
        self.click(cx, "switch-player")?;
        self.page(cx, Page::Player, "back at player workspace")
            .await?;
        self.wait(cx, "settled player shelf", |d, _, cx| {
            d.read(cx).shelf.is_some() && !d.read(cx).home_selection.is_reading()
        })
        .await?;
        self.checkpoint(cx, "05-player")
    }

    async fn open_modules(&self, cx: &mut AsyncApp) -> Result<()> {
        self.click(cx, "suite-package")?;
        self.visible(cx, "activate-suite").await
    }

    async fn close_modules(&self, cx: &mut AsyncApp) -> Result<()> {
        self.press(cx, "escape")?;
        self.wait(cx, "module sheet closed", |_, w, cx| {
            !w.has_active_sheet(cx)
        })
        .await
    }
}

#[derive(Serialize)]
struct Trace {
    scene: &'static str,
    elapsed_ms: u128,
    fixture_ms: u128,
    png_write_ms: u128,
    status: &'static str,
    error: Option<String>,
    steps: Vec<Step>,
    motion_analysis: Option<motion::Analysis>,
}

pub(super) fn run(args: impl Iterator<Item = OsString>) -> Result<()> {
    let args = Args::parse(args)?;
    // The debug desktop view tree is deeper than the default Windows stack.
    // Keep the extra stack specific to the development-only GUI session.
    std::thread::Builder::new()
        .name("ylmcl-ui-replay".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(move || run_session(args))?
        .join()
        .map_err(|_| io::Error::other("The replay GUI thread panicked"))?
}

fn run_session(args: Args) -> Result<()> {
    fs::create_dir(&args.output)?;
    let data = tempfile::Builder::new()
        .prefix("ylmcl-ui-replay-")
        .tempdir()?;
    // Quarantine only this disposable profile, including an interrupted run.
    fs::write(data.path().join(".ylmcl-test-root"), [])?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()?;
    let fixture_started = Instant::now();
    let fixture = fixture::Fixture::start(&runtime, data.path(), matches!(args.scene, Scene::AgentPlayer))?;
    let mut sample = if matches!(args.scene, Scene::AgentOperator) {
        operator::Sample::open(data.path(), &fixture.service)?
    }else {None};
    let games = game_search::example(matches!(args.scene, Scene::AgentPlayer))?;
    let folder = games.as_ref().map(|dir| dir.path().to_owned());
    let fixture_ms = fixture_started.elapsed().as_millis();
    let (scene, capture) = (args.scene, args.capture);
    let agent_output = args.output.clone();
    let is_agent = matches!(scene, Scene::AgentPlayer | Scene::AgentOperator);
    let task = fixture.task.clone();
    let workbench = Workbench::new(
        data.path().to_path_buf(),
        fixture.service.clone(),
        runtime.handle().clone(),
    );

    let outcome = Rc::new(RefCell::new(None));
    let selections=crate::server::workspace::SelectionExit::default();
    let selection_observer=selections.clone();
    let result = outcome.clone();
    let started = Instant::now();
    application()
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(art::Art)
        .run(move |cx| {
            cx.set_global(crate::launch_feedback::TestClipboard::default());
            cx.set_global(selection_observer);
            if let Some(dir) = folder {
                cx.set_global(crate::player::library::discovery::SearchFixture(dir));
            }
            let opened = workbench.open(
                matches!(
                    scene,
                    Scene::Operator | Scene::OperatorMotion | Scene::AgentOperator
                ),
                |options| {
                    options.show = false;
                    options.focus = false;
                },
                cx,
            );
            match opened {
                Ok((window, desktop)) => {
                    cx.spawn(async move |cx| {
                        let mut driver = Driver {
                            window,
                            desktop,
                            started,
                            capture,
                            steps: Vec::new(),
                            frames: Vec::new(),
                            motion_analysis: None,
                        };
                        let run = match scene {
                            Scene::Player => driver.player(cx, &task).await,
                            Scene::Operator => driver.operator(cx).await,
                            Scene::OperatorMotion => driver.operator_motion(cx).await,
                            Scene::AgentPlayer | Scene::AgentOperator => {
                                driver.agent(cx, &agent_output).await
                            }
                        };
                        result.replace(Some((
                            run,
                            driver.steps,
                            driver.frames,
                            driver.motion_analysis,
                        )));
                        cx.update(|cx| cx.quit());
                    })
                    .detach();
                }
                Err(error) => {
                    result.replace(Some((Err(error), Vec::new(), Vec::new(), None)));
                    cx.quit();
                }
            }
        });
    let (_, saved)=runtime.block_on(async {
        tokio::join!(fixture.service.shutdown(),selections.finish())
    });
    saved.map_err(std::io::Error::other)?;
    if let Some(s)=&mut sample {s.finish()?;}
    else if is_agent && data.path().join("server-suite/program/current").is_file(){
        // A suite may have been enabled by dropping its signed ZIP in this
        // temporary profile. End the matching manager before retiring it.
        ylmcl_desktop_host::suite_install::deactivate(data.path()).map_err(io::Error::other)?;
    }
    drop(sample);
    let (result, steps, frames, motion_analysis) = outcome
        .borrow_mut()
        .take()
        .ok_or_else(|| io::Error::other("Launcher exited before the replay finished"))?;
    let mut trace = Trace {
        scene: scene.name(),
        elapsed_ms: started.elapsed().as_millis(),
        fixture_ms,
        png_write_ms: 0,
        status: if result.is_ok() { "passed" } else { "failed" },
        error: result.as_ref().err().map(ToString::to_string),
        steps,
        motion_analysis,
    };
    drop(fixture);
    drop(runtime);
    data.close()?;
    if !is_agent {
        publish(&args.output, frames, &mut trace)?;
        println!("{}", args.output.join("trace.json").display());
    }
    result
}

fn publish(output: &Path, frames: Vec<Frame>, trace: &mut Trace) -> Result<()> {
    let started = Instant::now();
    for (key, image) in frames {
        // GPU readback is already complete. A single fixed PNG filter avoids
        // re-scoring all filters for every row in an unoptimized dev build.
        let file = fs::File::create(output.join(format!("{key}.png")))?;
        write_png_file(file, &image)?;
    }
    trace.png_write_ms = started.elapsed().as_millis();
    let html = include_str!("replay/report.html").replace(
        "/*EMBEDDED_TRACE*/null",
        &serde_json::to_string(trace)?.replace('<', "\\u003c"),
    );
    fs::write(output.join("index.html"), html)?;
    fs::write(output.join("trace.json"), serde_json::to_vec_pretty(trace)?)?;
    Ok(())
}

fn write_png(path: &Path, image: &RgbaImage) -> Result<()> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    write_png_file(file, image)
}

fn write_png_file(file: fs::File, image: &RgbaImage) -> Result<()> {
    let mut buffer = io::BufWriter::new(file);
    PngEncoder::new_with_quality(&mut buffer, CompressionType::Fast, FilterType::Sub).write_image(
        image,
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    buffer.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Args;
    use std::{ffi::OsString, path::PathBuf};

    fn parsed(parts: &[&str]) -> gpui_kit::Result<Args> {
        Args::parse(parts.iter().copied().map(OsString::from))
    }

    #[test]
    fn replay_options_keep_the_profile_out_of_the_cli() {
        let args = parsed(&["operator", "proof", "--check"]).unwrap();
        assert_eq!(args.scene.name(), "operator");
        assert_eq!(args.output, PathBuf::from("proof"));
        assert!(!args.capture);
        assert!(parsed(&["player", "proof"]).unwrap().capture);
        assert!(parsed(&["player", "proof", "--data-dir", "real"]).is_err());
        assert!(parsed(&["unknown", "proof"]).is_err());
        assert!(parsed(&["player"]).is_err());
    }
}
