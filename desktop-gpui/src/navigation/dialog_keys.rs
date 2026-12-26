//! Exercise the same GPUI dialog and built-in footers that guard destructive
//! operations in both workspaces. No effect here touches a real file.
use gpui_kit::{
    AppContext as _, Context, IntoElement, ParentElement, Render, TestAppContext, Window,
    WindowHandle,
    component::{
        Disableable, Root, WindowExt,
        button::Button,
        input::{Input, InputState},
    },
    div, px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use std::{cell::Cell, rc::Rc, time::Duration};

const WAIT: Duration = Duration::from_secs(5);

struct EmptyHost;
impl Render for EmptyHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
fn open(cx: &mut TestAppContext) -> WindowHandle<Root> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        super::init(cx)
    });
    cx.open_window(size(px(950.), px(700.)), |w, cx| {
        let host = cx.new(|_| EmptyHost);
        Root::new(host, w, cx)
    })
}
#[gpui_kit::test]
async fn focused_cancel_cannot_confirm_an_alert(cx: &mut TestAppContext) {
    let window = open(cx);
    for (keys, expect_yes) in [
        (&["enter"][..], false),
        (&["tab", "enter"][..], true),
        (&["tab", "shift-tab", "enter"][..], false),
        (&["escape"][..], false),
    ] {
        let yes = Rc::new(Cell::new(0));
        let no = Rc::new(Cell::new(0));
        cx.update_window(window.into(), |_, w, cx| {
            let yes = yes.clone();
            let no = no.clone();
            w.open_alert_dialog(cx, move |d, _, _| {
                let yes = yes.clone();
                let no = no.clone();
                d.confirm()
                    .centered()
                    .title("移除副本？")
                    .cancel_text("保留")
                    .ok_text("移除")
                    .on_cancel(move |_, _, _| {
                        no.set(no.get() + 1);
                        true
                    })
                    .on_ok(move |_, _, _| {
                        yes.set(yes.get() + 1);
                        true
                    })
            })
        })
        .unwrap();
        cx.wait_for(window.into(), WAIT, |w, _| {
            w.try_find("ok").is_some() && w.try_find("cancel").is_some()
        })
        .await;
        cx.run_until_parked();
        for &key in keys {
            cx.update_window(window.into(), |_, w, cx| w.press(key, cx))
                .unwrap();
            cx.run_until_parked();
        }
        assert_eq!(
            yes.get(),
            i32::from(expect_yes),
            "confirmation after {keys:?}"
        );
        assert_eq!(
            no.get(),
            i32::from(!expect_yes),
            "cancellation after {keys:?}"
        );
        cx.wait_for(window.into(), WAIT, |w, _| w.try_find("ok").is_none())
            .await;
    }
}

#[gpui_kit::test]
async fn enter_in_a_form_stays_on_the_control_and_esc_closes_it(cx: &mut TestAppContext) {
    let window = open(cx);
    let invoked = Rc::new(Cell::new(0));
    let clicked = invoked.clone();
    cx.update_window(window.into(), |_, w, cx| {
        let input = cx.new(|cx| InputState::new(w, cx));
        w.open_dialog(cx, move |d, _, _| {
            let counter = clicked.clone();
            d.centered()
                .title("选择下一步")
                .child(Input::new(&input).id("inside-dialog"))
                .child(
                    Button::new("blocked")
                        .label("不可用")
                        .disabled(true)
                        .on_click(|_, _, _| panic!("disabled control activated")),
                )
                .child(
                    Button::new("preview")
                        .label("预览")
                        .on_click(move |_, _, _| counter.set(counter.get() + 1)),
                )
        })
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("inside-dialog").is_some()
    })
    .await;
    cx.run_until_parked();
    cx.update_window(window.into(), |_, w, cx| {
        w.click("inside-dialog", cx);
        w.input("示范", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(invoked.get(), 0);
    for key in ["tab", "enter", "space"] {
        cx.update_window(window.into(), |_, w, cx| {
            assert!(w.try_find("inside-dialog").is_some());
            assert_eq!(w.find("blocked").disabled(), Some(true));
            w.press(key, cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(invoked.get(), 2);
    cx.update_window(window.into(), |_, w, cx| w.press("escape", cx))
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("inside-dialog").is_none()
    })
    .await;
}
