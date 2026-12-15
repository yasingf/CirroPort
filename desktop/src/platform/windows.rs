use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::MARGINS, Shell::*, WindowsAndMessaging::*},
};

fn hwnd(w: &Shell) -> Option<HWND> {
    w.window()
        .with_winit_window(|win| match win.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
            _ => None,
        })
        .flatten()
}
pub(super) fn backdrop(w: &Shell) {
    let Some(h) = hwnd(w) else { return };
    let t = w.global::<CirroTheme>();
    let mode: i32 = if t.get_material() == 0 {
        DWMSBT_TRANSIENTWINDOW
    } else {
        DWMSBT_MAINWINDOW
    };
    // All pointers are stack values used during the call, on the window's owning thread.
    unsafe {
        let attr = |key: i32, value: i32| {
            DwmSetWindowAttribute(h, key as u32, (&value as *const i32).cast(), 4)
        };
        attr(DWMWA_USE_IMMERSIVE_DARK_MODE, t.get_dark() as i32);
        attr(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
        let margin = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let ok = attr(DWMWA_SYSTEMBACKDROP_TYPE, mode) >= 0
            && DwmExtendFrameIntoClientArea(h, &margin) >= 0;
        t.set_native_glass(ok);
        let mut enabled = 1i32;
        if SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        ) != 0
        {
            t.set_reduce_motion(enabled == 0);
        }
    }
}

thread_local! {static OWNER:RefCell<Option<slint::Weak<Shell>>>=const { RefCell::new(None) };}
const TRAY: u32 = WM_APP + 41;
fn icon(h: HWND, speed: &str) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: unsafe {
            LoadIconW(
                GetModuleHandleW(std::ptr::null()),
                std::ptr::without_provenance(1),
            )
        },
        ..Default::default()
    };
    for (dst, src) in data
        .szTip
        .iter_mut()
        .take(127)
        .zip(format!("CirroPort  ↓ {speed}").encode_utf16())
    {
        *dst = src
    }
    data
}
unsafe extern "system" fn tray_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == TRAY && matches!(lp as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
        let _ = slint::invoke_from_event_loop(|| {
            OWNER.with(|x| {
                if let Some(w) = x.borrow().as_ref().and_then(|h| h.upgrade()) {
                    reopen(&w);
                }
            });
        });
        return 0;
    }
    if msg == WM_NCDESTROY {
        let data = icon(h, "");
        Shell_NotifyIconW(NIM_DELETE, &data);
        RemoveWindowSubclass(h, Some(tray_proc), id);
    }
    DefSubclassProc(h, msg, wp, lp)
}
pub(super) fn tray(w: &Shell) {
    let Some(h) = hwnd(w) else { return };
    let ui = w.global::<Ui>();
    let data = icon(h, &ui.get_speed());
    if data.hIcon.is_null() {
        return;
    }
    unsafe {
        if SetWindowSubclass(h, Some(tray_proc), 1, 0) != 0
            && Shell_NotifyIconW(NIM_ADD, &data) != 0
        {
            OWNER.with(|x| x.replace(Some(w.as_weak())));
            ui.set_tray(true);
        }
    }
}
pub(super) fn speed(w: &Shell) {
    if let Some(h) = hwnd(w) {
        let data = icon(h, &w.global::<Ui>().get_speed());
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }
}
