//! Development-only proof: real YLMCL picker + GPUI Kit input + hidden DX readback.
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../src/disclosure.rs"]
mod disclosure;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../src/picker.rs"]
mod picker;

#[cfg(not(windows))]
fn main() {
    eprintln!("This replay probe requires the Windows GPUI renderer.");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() -> gpui_kit::Result<()> {
    replay::run()
}

#[cfg(windows)]
mod replay {
    use crate::picker::{self, Choice, Confirm, Field, Picker};
    use gpui_kit::{
        component::ActiveTheme as _,
        test::{TestSupportExt as _, TestWindowExt as _},
        *,
    };
    use image::RgbaImage;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use serde::Serialize;
    use std::{
        fs, io,
        path::PathBuf,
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
            return fail("Expected a native Windows test window");
        };
        let mut pid = 0;
        // Read only the visibility of our own window and whether our process is foreground.
        // No desktop capture, foreground window metadata, or global input.
        let visible = unsafe { IsWindowVisible(native.hwnd.get()) != 0 };
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
        if visible || pid == std::process::id() {
            return fail("Replay window unexpectedly became visible or foreground");
        }
        Ok(())
    }

    fn fail<T>(reason: &str) -> Result<T> {
        Err(io::Error::other(reason).into())
    }

    struct Scene {
        picker: Picker,
        commits: Vec<String>,
        _subscription: Subscription,
    }

    impl Render for Scene {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let theme = cx.theme();
            div()
                .size_full()
                .bg(theme.background)
                .text_color(theme.foreground)
                .p_6()
                .flex()
                .flex_col()
                .gap_3()
                .child("版本选择 · 本地测试数据")
                .child(
                    div()
                        .id("fixture-picker")
                        .w(px(290.))
                        .h(px(42.))
                        .child(
                            Field::new(&self.picker)
                                .accessibility_label("游戏版本")
                                .placeholder("选择游戏版本"),
                        )
                        .test_support(),
                )
        }
    }

    struct Driver<'a> {
        cx: &'a mut App,
        window: AnyWindowHandle,
        scene: Entity<Scene>,
    }

    impl<'a> Driver<'a> {
        fn start(cx: &'a mut App) -> Result<Self> {
            init(cx);
            let (window, scene) = open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(40.), px(40.)),
                        size(px(460.), px(320.)),
                    ))),
                    titlebar: None,
                    focus: false,
                    show: false,
                    ..WindowOptions::default()
                },
                cx,
                |window, cx| {
                    let picker = picker::new(window, cx);
                    picker::sync(
                        &picker,
                        vec![
                            Choice::new("1.21.1", "Minecraft 1.21.1", "正式版"),
                            Choice::new("1.20.1", "Minecraft 1.20.1", "正式版 · 整合包常用版本"),
                            Choice::new("1.19.2", "Minecraft 1.19.2", "正式版"),
                        ],
                        None,
                        window,
                        cx,
                    );
                    cx.new(|cx| {
                        let subscription =
                            cx.subscribe(&picker, |scene: &mut Scene, _, event: &Confirm, _| {
                                scene.commits.push(event.0.clone());
                            });
                        Scene {
                            picker,
                            commits: Vec::new(),
                            _subscription: subscription,
                        }
                    })
                },
            )?;
            cx.update_window(window, |_, window, cx| {
                check_hidden(window)?;
                window.render_frame(cx);
                check_hidden(window)
            })??;
            Ok(Self { cx, window, scene })
        }

        fn action(&mut self, action: impl FnOnce(&mut Window, &mut App)) -> Result<()> {
            self.cx.update_window(self.window, |_, window, cx| {
                check_hidden(window)?;
                action(window, cx);
                check_hidden(window)
            })??;
            Ok(())
        }

        fn sample(&mut self, clock: Instant, at_ms: u64, label: &'static str) -> Result<Sample> {
            wait_until(clock, at_ms);
            self.cx.update_window(self.window, |_, window, cx| {
                check_hidden(window)?;
                window.render_frame(cx);
                let actual_ms = millis(clock);
                let focus = window.focused(cx);
                let started = Instant::now();
                let surface = window.render_to_image()?;
                let readback_ms = millis(started);
                // Windows can allocate the initial hidden surface at monitor size.
                // Preserve the picker region at native resolution, without rescaling.
                let scale = window.scale_factor();
                let width = ((390.0 * scale).ceil() as u32).min(surface.width());
                let height = ((325.0 * scale).ceil() as u32).min(surface.height());
                let popup_top = (f32::from(window.find("fixture-picker").bounds().bottom()) * scale)
                    .ceil() as u32;
                let pixels = image::imageops::crop_imm(&surface, 0, 0, width, height).to_image();
                check_hidden(window)?;
                Ok(Sample {
                    at_ms,
                    label,
                    readback_ms,
                    popup_top,
                    actual_ms,
                    pixels,
                    focus,
                })
            })?
        }

        fn open_picker(&mut self) -> Result<Instant> {
            let opened = Instant::now();
            self.action(|w, cx| w.click("fixture-picker", cx))?;
            Ok(opened)
        }

        fn escape(&mut self) -> Result<()> {
            self.action(|w, cx| w.press("escape", cx))
        }

        fn run_scenario(&mut self) -> Result<(Vec<Sample>, f64, bool)> {
            self.action(|w, cx| w.hover("fixture-picker", cx))?;
            let mut frames = vec![self.sample(Instant::now(), 0, "初始 · 悬停")?];
            // Copying a GPU surface back to the CPU stalls the app. Retake the
            // same opening for each sample so readback cannot shift later input.
            for (at_ms, label) in [
                (20, "打开 · 早段"),
                (50, "打开 · 中段"),
                (80, "打开 · 后段"),
            ] {
                let opened = self.open_picker()?;
                frames.push(self.sample(opened, at_ms, label)?);
                self.escape()?;
            }
            let opened = self.open_picker()?;
            wait_until(opened, 80);
            let interrupt_ms = millis(opened);
            if interrupt_ms >= 150.0 {
                return fail("Failed to dispatch Escape during the 150 ms entrance");
            }
            // This take has no readback before the interrupt.
            self.escape()?;
            frames.push(self.sample(Instant::now(), 0, "动画中按下 Esc · 关闭")?);

            // Another take: Esc followed by Enter with no readback in between.
            let opened = self.open_picker()?;
            wait_until(opened, 80);
            self.escape()?;
            let reopened_at = Instant::now();
            self.action(|w, cx| w.press("enter", cx))?;
            frames.push(self.sample(reopened_at, 75, "紧接着用 Enter 再打开")?);
            self.escape()?;
            frames.push(self.sample(Instant::now(), 0, "再次按 Esc · 关闭")?);

            if !self.scene.read(self.cx).commits.is_empty() {
                return fail("Esc or the keyboard reopen committed a version");
            }
            let returned_focus = frames[4].focus.as_ref();
            if returned_focus.is_none()
                || frames[5].focus.as_ref() == returned_focus
                || frames[6].focus.as_ref() != returned_focus
            {
                return fail(
                    "Esc / keyboard reopen did not produce the expected focus transitions",
                );
            }
            if frames.iter().any(|frame| {
                frame.pixels.dimensions() != frames[0].pixels.dimensions()
                    || frame.popup_top != frames[0].popup_top
            }) {
                return fail("The evidence region changed while capturing the picker");
            }
            let opened = popup_diff(&frames[0], &frames[1]);
            let early = popup_diff(&frames[1], &frames[2]);
            let late = popup_diff(&frames[2], &frames[3]);
            let closed = popup_diff(&frames[0], &frames[4]);
            let reopened = popup_diff(&frames[4], &frames[5]);
            let visual_passed =
                opened >= 100 && early >= 100 && late >= 100 && closed <= 10 && reopened >= 100;
            if !visual_passed {
                eprintln!(
                    "popup changed pixels: opened={opened}, early={early}, late={late}, closed={closed}, reopened={reopened}"
                );
                let a = &frames[0].pixels;
                let b = &frames[1].pixels;
                let any = a.pixels().zip(b.pixels()).filter(|(l, r)| l != r).count();
                eprintln!(
                    "raster {:?} with {any} changed pixels overall, samples {:?}",
                    a.dimensions(),
                    frames.iter().map(|f| f.actual_ms).collect::<Vec<_>>()
                );
            }
            Ok((frames, interrupt_ms, visual_passed))
        }
    }

    fn wait_until(clock: Instant, ms: u64) {
        if let Some(delay) =
            (clock + Duration::from_millis(ms)).checked_duration_since(Instant::now())
        {
            std::thread::sleep(delay);
        }
    }

    fn popup_diff(a: &Sample, b: &Sample) -> usize {
        a.pixels
            .enumerate_pixels()
            .filter(|&(x, y, value)| {
                y >= a.popup_top
                    && b.pixels
                        .get_pixel_checked(x, y)
                        .is_some_and(|pixel| pixel != value)
            })
            .count()
    }

    struct Sample {
        at_ms: u64,
        label: &'static str,
        readback_ms: f64,
        actual_ms: f64,
        pixels: RgbaImage,
        popup_top: u32,
        focus: Option<FocusHandle>,
    }

    #[derive(Serialize)]
    struct Frame {
        file: String,
        planned_ms: u64,
        actual_ms: f64,
        label: &'static str,
        readback_ms: f64,
    }

    #[derive(Serialize)]
    struct Report {
        startup_ms: f64,
        warmup_ms: f64,
        interrupt_ms: Vec<f64>,
        replay_ms: Vec<f64>,
        visual_passed: bool,
        png_write_ms: f64,
        width: u32,
        height: u32,
        frames: Vec<Frame>,
    }

    fn millis(from: Instant) -> f64 {
        from.elapsed().as_secs_f64() * 1_000.0
    }

    pub fn run() -> Result<()> {
        let mut args = std::env::args_os().skip(1);
        let Some(output) = args.next().map(PathBuf::from) else {
            return fail("Usage: ui-replay <new output directory> [repeat count: 1-20]");
        };
        let repeat = args
            .next()
            .map(|value| value.to_string_lossy().parse::<usize>())
            .transpose()?
            .unwrap_or(1);
        if !(1..=20).contains(&repeat) || args.next().is_some() {
            return fail("Expected a repeat count between 1 and 20");
        }
        let result = std::rc::Rc::new(std::cell::RefCell::new(None));
        let return_value = result.clone();
        application().with_assets(assets::Assets).run(move |cx| {
            *return_value.borrow_mut() = Some(run_on_ui_thread(cx, output, repeat));
            cx.quit();
        });
        let completed = result.borrow_mut().take();
        completed.unwrap_or_else(|| fail("GPUI exited before running the replay"))
    }

    fn run_on_ui_thread(cx: &mut App, output: PathBuf, repeat: usize) -> Result<()> {
        let started = Instant::now();
        let mut driver = Driver::start(cx)?;
        let startup_ms = millis(started);
        // First materialize lazy text and popup render resources outside the timed runs.
        let warmup_start = Instant::now();
        let opened = driver.open_picker()?;
        driver.sample(opened, 0, "warmup")?;
        driver.escape()?;
        let warmup_ms = millis(warmup_start);
        let mut interrupt_ms = Vec::with_capacity(repeat);
        let mut replay_ms = Vec::with_capacity(repeat);
        let mut latest = Vec::new();
        let mut visual_passed = true;
        for _ in 0..repeat {
            let start = Instant::now();
            let (frames, interrupted_at, passed) = driver.run_scenario()?;
            visual_passed &= passed;
            latest = frames;
            interrupt_ms.push(interrupted_at);
            replay_ms.push(millis(start));
            if !passed {
                break;
            }
        }
        driver.action(|w, _| w.remove_window())?;
        // Never write over a previous run; publish the manifest after all PNGs.
        fs::create_dir(&output)?;
        let write_started = Instant::now();
        let (width, height) = latest[0].pixels.dimensions();
        let frames = latest
            .into_iter()
            .enumerate()
            .map(|(index, sample)| {
                let file = format!("frame-{index:02}.png");
                sample.pixels.save(output.join(&file))?;
                Ok::<_, image::ImageError>(Frame {
                    file,
                    planned_ms: sample.at_ms,
                    actual_ms: sample.actual_ms,
                    label: sample.label,
                    readback_ms: sample.readback_ms,
                })
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let report = Report {
            startup_ms,
            warmup_ms,
            interrupt_ms,
            replay_ms,
            visual_passed,
            png_write_ms: millis(write_started),
            width,
            height,
            frames,
        };
        let json = serde_json::to_string_pretty(&report)?;
        fs::write(output.join("replay.json"), &json)?;
        println!("{json}");
        if visual_passed {
            Ok(())
        } else {
            fail("Frames did not demonstrate the interrupted transition; evidence was retained")
        }
    }
}
