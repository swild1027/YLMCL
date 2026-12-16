//! Opt-in integration test of the actual registered drop target. The test
//! drives the receiving side of OLE only, with no mouse or clipboard changes.
use anyhow::{Context, Result, ensure};
use std::{cell::RefCell, os::windows::ffi::OsStrExt, path::Path};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, POINTL, RECT},
        Graphics::Gdi::ClientToScreen,
        System::{
            Com::IDataObject,
            Ole::{DROPEFFECT_COPY, IDropTarget},
            SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS},
        },
        UI::{
            Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName},
            WindowsAndMessaging::{GetClientRect, IsWindowVisible},
        },
    },
    core::PCWSTR,
};

thread_local! {
    static RECEIVER:RefCell<Option<(HWND,IDropTarget)>>=const{RefCell::new(None)};
}
pub(super) fn remember(hwnd: HWND, receiver: &IDropTarget) {
    RECEIVER.with(|slot| slot.replace(Some((hwnd, receiver.clone()))));
}
pub(super) fn forget(hwnd: HWND) {
    RECEIVER.with(|slot| {
        if slot.borrow().as_ref().is_some_and(|(h, _)| *h == hwnd) {
            slot.take();
        }
    });
}

/// Exercise the active test thread's invisible receiver with an OS-created
/// IDataObject. Never look up a target across a thread or process boundary.
pub fn replay_file_drop(hwnd: isize, path: &Path) -> Result<()> {
    let (window, target) = RECEIVER
        .with(|slot| slot.borrow().clone())
        .context("No registered drop target on the replay thread")?;
    ensure!(
        window.0 as isize == hwnd && path.is_absolute(),
        "Wrong test window or sample root"
    );
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: callback and window run on the same COM-initialized thread.
    // The interface references and the null-terminated path outlive every call.
    unsafe {
        ensure!(
            !IsWindowVisible(window).as_bool(),
            "A visible window cannot accept test input"
        );
        let mut rect = RECT::default();
        GetClientRect(window, &mut rect)?;
        let mut pos = POINT {
            x: rect.right / 2,
            y: rect.bottom / 2,
        };
        ClientToScreen(window, &mut pos).ok()?;
        let point = POINTL { x: pos.x, y: pos.y };
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)?;
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        let mut effect = DROPEFFECT_COPY;
        target.DragEnter(&data, MK_LBUTTON, point, &mut effect)?;
        if effect != DROPEFFECT_COPY {
            target.DragLeave()?;
            anyhow::bail!("Receiver refused a shell file");
        }
        if let Err(error) = target.DragOver(MK_LBUTTON, point, &mut effect) {
            let _ = target.DragLeave();
            return Err(error.into());
        }
        target.Drop(&data, MODIFIERKEYS_FLAGS(0), point, &mut effect)?;
        ensure!(effect == DROPEFFECT_COPY, "Unexpected operation");
    }
    Ok(())
}
