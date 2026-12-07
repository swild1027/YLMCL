//! A bounded sequence of native GPUI events against one clock. No texture
//! readback, image encode, or disk output while the events are in progress.
use super::{
    Condition, Driver, Input, Target, find_visible, issue, locate_pointer, pointer, position,
};
use gpui_kit::{test::TestWindowExt as _, *};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const FRAME_US: u64 = 16_667;
const MAX_STEPS: usize = 200;
const MAX_MS: u64 = 5_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Step {
    at_ms: u64,
    event: Event,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum Button {
    #[default]
    Left,
    Right,
    Middle,
}

impl From<Button> for MouseButton {
    fn from(button: Button) -> Self {
        match button {
            Button::Left => Self::Left,
            Button::Right => Self::Right,
            Button::Middle => Self::Middle,
        }
    }
}

fn single() -> usize {
    1
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Move {
        target: Target,
    },
    Down {
        #[serde(default)]
        button: Button,
        #[serde(default = "single")]
        clicks: usize,
    },
    Up {
        #[serde(default)]
        button: Button,
        #[serde(default = "single")]
        clicks: usize,
    },
    Press {
        key: String,
    },
    Scroll {
        dx: f32,
        dy: f32,
    },
    Expect {
        target: Target,
        state: Condition,
    },
    /// Captures actual paint instructions at a point, never reads the GPU.
    /// Suitable for comparing hover/overlay state at the same location.
    Paint {
        target: Target,
    },
}

impl Event {
    fn name(&self) -> &'static str {
        match self {
            Self::Move { .. } => "move",
            Self::Down { .. } => "down",
            Self::Up { .. } => "up",
            Self::Press { .. } => "press",
            Self::Scroll { .. } => "scroll",
            Self::Expect { .. } => "expect",
            Self::Paint { .. } => "paint",
        }
    }
}

fn elapsed_ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1_000.0
}

fn validate(steps: &[Step], lateness_ms: u64, input: &Input) -> Result<()> {
    if steps.is_empty()
        || steps.len() > MAX_STEPS
        || steps.last().is_some_and(|s| s.at_ms > MAX_MS)
        || steps.windows(2).any(|w| w[0].at_ms > w[1].at_ms)
        || !(1..=100).contains(&lateness_ms)
        || input.pressed
        || input.tainted
    {
        return Err(issue("Timeline needs a released pointer, 1–200 ordered events in 0..5000 ms, and lateness tolerance 1..100 ms").into());
    }
    let mut held = None;
    let mut positioned = input.position.is_some();
    for step in steps {
        match &step.event {
            Event::Move { .. } => positioned = true,
            Event::Down { button, clicks }
                if positioned && held.is_none() && (1..=3).contains(clicks) =>
            {
                held = Some((*button, *clicks))
            }
            Event::Up { button, clicks } if held == Some((*button, *clicks)) => held = None,
            Event::Down { .. } | Event::Up { .. } => {
                return Err(issue(
                    "Move the pointer before button input and pair every down with the same up",
                )
                .into());
            }
            Event::Scroll { dx, dy } if !positioned || dx.abs() > 2000. || dy.abs() > 2000. => {
                return Err(
                    issue("Scroll needs a pointer and deltas within ±2000 logical pixels").into(),
                );
            }
            Event::Expect {
                target: Target::Point { .. },
                ..
            } => return Err(issue("An expected control state needs an element target").into()),
            _ => {}
        }
    }
    if held.is_some() {
        return Err(issue("Timeline must finish with the mouse button released").into());
    }
    Ok(())
}

async fn wait_at(cx: &AsyncApp, time: Instant) {
    if let Some(rest) = time.checked_duration_since(Instant::now()) {
        // Sleep off the UI thread; let real debounce, tooltip and motion timers run.
        cx.background_executor()
            .spawn(async move {
                std::thread::sleep(rest);
            })
            .await;
    }
}

impl Driver {
    pub(super) async fn timeline(
        &self,
        cx: &mut AsyncApp,
        input: &mut Input,
        steps: Vec<Step>,
        lateness_ms: u64,
    ) -> Result<Value> {
        validate(&steps, lateness_ms, input)?;
        self.update(cx, |w, cx| {
            // Reject invalid keys before dispatching any part of the gesture.
            for step in &steps {
                if let Event::Press { key } = &step.event {
                    Keystroke::parse_with_os(key, cx.platform_info().os)
                        .map_err(|error| issue(error.to_string()))?;
                }
            }
            w.render_frame(cx);
            Ok(())
        })?;
        let started = Instant::now();
        let mut next_frame_us = FRAME_US;
        let mut draws = 0;
        let mut skipped_draws = 0;
        let mut held: Option<Button> = None;
        let mut records = Vec::with_capacity(steps.len());
        let mut worst_lateness: f64 = 0.;
        let mut expectations_pass = true;
        let mut interrupted = false;
        for step in &steps {
            let deadline = started + Duration::from_millis(step.at_ms);
            // Approximate a display cadence in the hidden window. Prioritize
            // due input over catch-up drawing if the host is busy.
            while started + Duration::from_micros(next_frame_us) < deadline {
                let frame_at = started + Duration::from_micros(next_frame_us);
                wait_at(cx, frame_at).await;
                let now = Instant::now();
                if now < deadline {
                    if let Err(error) = self.update(cx, |w, cx| {
                        w.render_frame(cx);
                        Ok(())
                    }) {
                        records.push(json!({"op":"frame","ok":false,"error":error.to_string()}));
                        interrupted = true;
                        break;
                    }
                    draws += 1;
                } else {
                    skipped_draws += 1;
                }
                let next = (started.elapsed().as_micros() as u64 / FRAME_US + 1) * FRAME_US;
                skipped_draws += next.saturating_sub(next_frame_us + FRAME_US) / FRAME_US;
                next_frame_us = next.max(next_frame_us + FRAME_US);
            }
            if interrupted {
                break;
            }
            wait_at(cx, deadline).await;
            let sent = self.update(cx, |w, cx| {
                let (actual, data) = deliver(w, cx, input, started, &mut held, &step.event)?;
                Ok((actual, data, page_at(self, cx)))
            });
            match sent {
                Ok((actual, data, page)) => {
                    let late = (actual - step.at_ms as f64).max(0.0);
                    worst_lateness = worst_lateness.max(late);
                    if matches!(step.event, Event::Expect { .. }) && data["matched"] != true {
                        expectations_pass = false;
                    }
                    records.push(json!({
                        "op":step.event.name(),"target_ms":step.at_ms,"actual_ms":actual,
                        "late_ms":late,"page":page,"ok":true,"result":data
                    }));
                }
                Err(error) => {
                    records.push(json!({
                        "op":step.event.name(),"target_ms":step.at_ms,"actual_ms":elapsed_ms(started),
                        "ok":false,"error":error.to_string()
                    }));
                    interrupted = true;
                    break;
                }
            }
        }
        if held.is_some() {
            // An implicit mouse-up could click or drop something. Refuse more
            // input on this disposable session rather than faking recovery.
            input.tainted = true;
        }
        let timing_ok = worst_lateness <= lateness_ms as f64;
        Ok(json!({
            "passed":!interrupted && timing_ok && expectations_pass,
            "completed":!interrupted, "timing_ok":timing_ok,
            "expectations_pass":expectations_pass, "max_lateness_ms":worst_lateness,
            "total_ms":elapsed_ms(started), "draws":draws,"skipped_draws":skipped_draws,
            "must_close":input.tainted,"events":records
        }))
    }
}

fn page_at(driver: &Driver, cx: &App) -> &'static str {
    super::page_name(driver.desktop.read(cx).page)
}

fn deliver(
    w: &mut Window,
    cx: &mut App,
    input: &mut Input,
    started: Instant,
    held: &mut Option<Button>,
    event: &Event,
) -> Result<(f64, Value)> {
    match event {
        Event::Expect { target, state } => {
            w.render_frame(cx);
            let actual = elapsed_ms(started);
            let el = find_visible(w, target)?;
            Ok((
                actual,
                json!({"matched":state.observed(el.as_ref()),"visible":el.is_some(),"expected":format!("{state:?}")}),
            ))
        }
        Event::Paint { target } => {
            w.render_frame(cx);
            let actual = elapsed_ms(started);
            // Pass through layout geometry and visible quads without reading
            // pixels or pretending to see sprites, effects or OS chrome.
            let at = if let Target::Point { .. } = target {
                locate_pointer(w, target)?
            } else {
                find_visible(w, target)?
                    .ok_or_else(|| issue("Paint probe target not visible"))?
                    .bounds()
                    .center()
            };
            let scaled = at.scale(w.scale_factor());
            let backgrounds: Vec<_> = w
                .painted_quads()
                .iter()
                .filter(|q| q.bounds.contains(&scaled) && q.content_mask.bounds.contains(&scaled))
                .rev()
                .take(8)
                .map(|q| format!("{:?}", q.background))
                .collect();
            Ok((
                actual,
                json!({"point":position(at),"background_quads":backgrounds}),
            ))
        }
        Event::Move { target } => {
            let p = locate_pointer(w, target)?;
            let event = MouseMoveEvent {
                position: p,
                modifiers: w.modifiers(),
                pressed_button: held.map(MouseButton::from),
            };
            let actual = elapsed_ms(started);
            w.dispatch_event(event.to_platform_input(), cx);
            input.position = Some(p);
            Ok((
                actual,
                json!({"position":position(p),"pressed":held.is_some()}),
            ))
        }
        Event::Down { button, clicks } => {
            let p = pointer(w, input)?;
            let event = MouseDownEvent {
                position: p,
                button: (*button).into(),
                modifiers: w.modifiers(),
                click_count: *clicks,
                first_mouse: false,
            };
            let actual = elapsed_ms(started);
            w.dispatch_event(event.to_platform_input(), cx);
            *held = Some(*button);
            Ok((actual, json!({"position":position(p),"pressed":true})))
        }
        Event::Up { button, clicks } => {
            let p = pointer(w, input)?;
            let event = MouseUpEvent {
                position: p,
                button: (*button).into(),
                modifiers: w.modifiers(),
                click_count: *clicks,
            };
            let actual = elapsed_ms(started);
            w.dispatch_event(event.to_platform_input(), cx);
            *held = None;
            Ok((actual, json!({"position":position(p),"pressed":false})))
        }
        Event::Press { key } => {
            let mut key = Keystroke::parse_with_os(key, cx.platform_info().os)
                .map_err(|error| issue(error.to_string()))?;
            key.modifiers |= w.modifiers();
            let event = KeyDownEvent {
                keystroke: key.clone(),
                is_held: false,
                prefer_character_input: false,
            };
            let actual = elapsed_ms(started);
            w.dispatch_event(event.to_platform_input(), cx);
            w.dispatch_event(KeyUpEvent { keystroke: key }.to_platform_input(), cx);
            Ok((actual, json!({})))
        }
        Event::Scroll { dx, dy } => {
            let p = pointer(w, input)?;
            let event = ScrollEvent {
                position: p,
                delta: ScrollDelta::Pixels(point(px(*dx), px(*dy))),
                modifiers: w.modifiers(),
                ..Default::default()
            };
            let actual = elapsed_ms(started);
            w.dispatch_event(event.to_platform_input(), cx);
            Ok((actual, json!({"position":position(p)})))
        }
    }
}
