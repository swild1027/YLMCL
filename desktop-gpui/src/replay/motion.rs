//! Frame-by-frame retakes of the real operator sheet. Readback stays out of the
//! input interval: the sink can block without changing when a probe is drawn.
use super::{Driver, Step};
use gpui_kit::{
    AsyncApp, MouseButton, Result,
    test::{TestEventExt as _, TestWindowExt as _},
};
use image::RgbaImage;
use serde::Serialize;
use std::{
    io,
    time::{Duration, Instant},
};

const OPEN_SAMPLES: &[(u64, &str)] = &[
    (0, "slide-000"),
    (17, "slide-017"),
    (33, "slide-033"),
    (50, "slide-050"),
    (67, "slide-067"),
    (83, "slide-083"),
    (100, "slide-100"),
    (117, "slide-117"),
    (133, "slide-133"),
    (150, "slide-150"),
    (167, "slide-167"),
    (200, "slide-200"),
];

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Closed,
    Enter,
    Interrupted,
    Reopened,
}

#[derive(Clone, Copy)]
pub(super) struct Probe {
    pub phase: Phase,
    pub target_ms: u64,
}

#[derive(Clone, Copy, Serialize)]
pub(super) struct Sample {
    pub phase: Phase,
    pub target_ms: u64,
    pub actual_ms: f64,
    pub anchor_left_px: Option<f32>,
    pub backdrop_luma: f32,
}

#[derive(Serialize)]
pub(super) struct TrajectoryPoint {
    pub actual_ms: f64,
    pub anchor_left_px: f32,
}

#[derive(Serialize)]
pub(super) struct Analysis {
    pub samples: usize,
    pub travel_px: f32,
    pub max_slide_gap_ms: f64,
    pub max_backward_px: f32,
    pub stable_at_ms: f64,
    pub first_dim_pct: f32,
    pub escaped_after_ms: f64,
    pub uninterrupted: Vec<TrajectoryPoint>,
}

impl Driver {
    pub(super) async fn operator_motion(&mut self, cx: &mut AsyncApp) -> Result<()> {
        self.visible(cx, "suite-package").await?;
        // Ensure module visuals have been decoded once before measuring motion.
        self.open_modules(cx).await?;
        cx.background_executor()
            .timer(Duration::from_millis(175))
            .await;
        self.update(cx, |w, cx| {
            w.render_frame(cx);
            let _ = w.render_to_image()?;
            Ok(())
        })?;
        self.close_modules(cx).await?;

        self.record_probe(
            cx,
            "before-click",
            Instant::now(),
            Probe {
                phase: Phase::Closed,
                target_ms: 0,
            },
        )?;
        // Cross-check the reconstructed pixels with geometry sampled in a
        // single real opening, without synchronous pixel reads in that interval.
        let clicked = self.click_for_motion(cx)?;
        let mut uninterrupted = Vec::with_capacity(OPEN_SAMPLES.len());
        for &(target_ms, _) in OPEN_SAMPLES {
            wait_uninterrupted(cx, clicked, target_ms).await;
            let point = self.update(cx, |w, cx| {
                w.render_frame(cx);
                let anchor = w
                    .try_find("activate-suite")
                    .ok_or_else(|| io::Error::other("The moving sheet anchor was not rendered"))?;
                Ok(TrajectoryPoint {
                    actual_ms: clicked.elapsed().as_secs_f64() * 1000.0,
                    anchor_left_px: anchor.bounds().scale(w.scale_factor()).origin.x.0,
                })
            })?;
            uninterrupted.push(point);
        }
        self.close_modules(cx).await?;
        for &(target_ms, name) in OPEN_SAMPLES {
            let clicked = self.click_for_motion(cx)?;
            wait_for_staged_draw(clicked, target_ms);
            self.record_probe(
                cx,
                name,
                clicked,
                Probe {
                    phase: Phase::Enter,
                    target_ms,
                },
            )?;
            self.close_modules(cx).await?;
        }
        let clicked = self.click_for_motion(cx)?;
        wait_uninterrupted(cx, clicked, 67).await;
        let escaped_after_ms = clicked.elapsed().as_secs_f64() * 1000.0;
        if escaped_after_ms >= 140.0 {
            return Err(io::Error::other("Escape missed the 150 ms entrance").into());
        }
        let escaped = Instant::now();
        self.close_modules(cx).await?;
        self.record_probe(
            cx,
            "escape-during-slide",
            escaped,
            Probe {
                phase: Phase::Interrupted,
                target_ms: 0,
            },
        )?;

        // Replay again so no image readback comes between Escape and reopening.
        let clicked = self.click_for_motion(cx)?;
        wait_uninterrupted(cx, clicked, 67).await;
        self.close_modules(cx).await?;
        let reopened = self.click_for_motion(cx)?;
        wait_for_staged_draw(reopened, 67);
        self.record_probe(
            cx,
            "immediate-reopen",
            reopened,
            Probe {
                phase: Phase::Reopened,
                target_ms: 67,
            },
        )?;
        self.close_modules(cx).await?;

        self.motion_analysis = Some(analyze(&self.steps, escaped_after_ms, uninterrupted)?);
        Ok(())
    }
}

impl Driver {
    fn click_for_motion(&self, cx: &mut AsyncApp) -> Result<Instant> {
        self.update(cx, |w, cx| {
            w.render_frame(cx);
            let trigger = w
                .try_find("suite-package")
                .filter(|el| el.visible())
                .ok_or_else(|| io::Error::other("The module-sheet trigger is not visible"))?;
            let center = trigger.bounds().center();
            w.pointer_move(center, None, cx);
            w.pointer_down(center, MouseButton::Left, cx);
            // The button action is on release, not on the preceding move/down.
            let released = Instant::now();
            w.pointer_up(center, MouseButton::Left, cx);
            Ok(released)
        })
    }
}

async fn wait_uninterrupted(cx: &AsyncApp, start: Instant, ms: u64) {
    if let Some(rest) = (start + Duration::from_millis(ms)).checked_duration_since(Instant::now()) {
        cx.background_executor()
            .spawn(async move { std::thread::sleep(rest) })
            .await;
    }
}

fn wait_for_staged_draw(start: Instant, ms: u64) {
    if let Some(rest) = (start + Duration::from_millis(ms)).checked_duration_since(Instant::now()) {
        // The retake explicitly draws the frame at the deadline. This wait is
        // on the dedicated hidden test thread; it is not the uninterrupted run.
        std::thread::sleep(rest);
    }
}

// Fixed probes in the empty middle-left area of this specific isolated
// operator fixture, away from slide content and buttons.
pub(super) fn backdrop_luma(image: &RgbaImage) -> f32 {
    let mut total = 0.0;
    for (x, y) in [(31, 52), (39, 57), (47, 61), (52, 67)] {
        let [r, g, b, _] = image
            .get_pixel(image.width() * x / 100, image.height() * y / 100)
            .0;
        total += 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
    }
    total / 4.0
}

fn analyze(
    steps: &[Step],
    escaped_after_ms: f64,
    uninterrupted: Vec<TrajectoryPoint>,
) -> Result<Analysis> {
    let slide: Vec<_> = steps
        .iter()
        .filter_map(|s| s.motion)
        .filter(|m| m.phase == Phase::Enter)
        .map(|m| {
            m.anchor_left_px.map(|x| (m, x)).ok_or_else(|| {
                io::Error::other("Missing the sheet's moving anchor in an entry frame")
            })
        })
        .collect::<std::result::Result<_, _>>()?;
    let Some((&(first, start), &(last, end))) = slide.first().zip(slide.last()) else {
        return Err(io::Error::other("No motion samples were rendered").into());
    };
    let travel_px = start - end;
    let max_backward_px = slide
        .windows(2)
        .map(|pair| pair[1].1 - pair[0].1)
        .fold(0.0, f32::max);
    let max_slide_gap_ms = slide
        .windows(2)
        .filter(|pair| pair[1].0.target_ms <= 167)
        .map(|pair| pair[1].0.actual_ms - pair[0].0.actual_ms)
        .fold(0.0, f64::max);
    let stable_at_ms = slide
        .iter()
        .rev()
        .take_while(|(_, x)| (x - end).abs() <= 2.0)
        .last()
        .map(|(m, _)| m.actual_ms)
        .unwrap_or(last.actual_ms);
    let before = steps
        .iter()
        .filter_map(|s| s.motion)
        .find(|m| m.phase == Phase::Closed)
        .ok_or_else(|| io::Error::other("No baseline for dimming comparison"))?;
    let interrupted = steps
        .iter()
        .filter_map(|s| s.motion)
        .find(|m| m.phase == Phase::Interrupted)
        .ok_or_else(|| io::Error::other("No evidence captured after Escape"))?;
    if slide.len() != OPEN_SAMPLES.len() || travel_px < 20.0 {
        return Err(
            io::Error::other(format!("Insufficient observed travel: {travel_px:.1} px")).into(),
        );
    }
    if interrupted.anchor_left_px.is_some()
        || (interrupted.backdrop_luma - before.backdrop_luma).abs() > 2.0
    {
        return Err(io::Error::other("Escape left the sheet or its dim layer on screen").into());
    }
    let first_dim_pct = if before.backdrop_luma > 0.0 {
        (1.0 - first.backdrop_luma / before.backdrop_luma) * 100.0
    } else {
        0.0
    };
    Ok(Analysis {
        samples: slide.len(),
        travel_px,
        max_backward_px,
        max_slide_gap_ms,
        stable_at_ms,
        first_dim_pct,
        escaped_after_ms,
        uninterrupted,
    })
}
