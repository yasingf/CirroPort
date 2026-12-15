use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::*,
        Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn},
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::MARGINS, HiDpi::GetDpiForWindow, Shell::*, WindowsAndMessaging::*},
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
        attr(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        attr(DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE as i32);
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
// A transparent extended frame still paints DWM caption glyphs on Windows 11
// if winit restores the caption when changing visibility or maximization.
const CAPTION: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;

thread_local! {
    static REGION: Cell<Option<(i32,i32,i32,bool)>> = const {Cell::new(None)};
}

pub(super) fn frame(w: &Shell) {
    let Some(h) = hwnd(w) else { return };
    OWNER.with(|x| x.replace(Some(w.as_weak())));
    unsafe {
        if SetWindowSubclass(h, Some(tray_proc), 1, 0) == 0 {
            return;
        }
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        SetWindowLongW(h, GWL_STYLE, (style & !CAPTION) as i32);
        SetWindowPos(
            h,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        update_region(h);
    }
}

unsafe fn update_region(h: HWND) {
    let mut rect = RECT::default();
    if IsIconic(h) != 0 || GetWindowRect(h, &mut rect) == 0 {
        return;
    }
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    if width <= 0 || height <= 0 {
        return;
    }
    let zoomed = IsZoomed(h) != 0;
    let scale = std::env::var("SLINT_SCALE_FACTOR")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 0.)
        .unwrap_or_else(|| GetDpiForWindow(h) as f32 / 96.);
    let diameter = (40. * scale).round() as i32;
    let state = (width, height, diameter, zoomed);
    // SetWindowRgn may synchronously send size messages.
    let old = REGION.with(|v| v.replace(Some(state)));
    if old == Some(state) {
        return;
    }
    if old.is_none_or(|v| v.3 != zoomed) {
        let _ = slint::invoke_from_event_loop(move || {
            OWNER.with(|x| {
                if let Some(w) = x.borrow().as_ref().and_then(|v| v.upgrade()) {
                    w.global::<Ui>().set_maximized(zoomed);
                }
            })
        });
    }
    let region = if zoomed {
        std::ptr::null_mut()
    } else {
        CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter)
    };
    // Only a successful SetWindowRgn transfers ownership of the region to Windows.
    if (!zoomed && region.is_null()) || SetWindowRgn(h, region, 1) == 0 {
        if !region.is_null() {
            DeleteObject(region);
        }
        REGION.with(|v| v.set(None));
    }
}

#[cfg(debug_assertions)]
pub(super) fn verify_frame(w: &Shell) {
    use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, GetWindowRgn, PtInRegion};
    let h = hwnd(w).expect("demo HWND");
    unsafe {
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        assert_eq!(style & CAPTION, 0, "native caption was re-enabled");
        let region = CreateRectRgn(0, 0, 0, 0);
        let kind = GetWindowRgn(h, region);
        let rounded = kind != 0 && PtInRegion(region, 0, 0) == 0 && PtInRegion(region, 40, 40) != 0;
        DeleteObject(region);
        let maximized = IsZoomed(h) != 0;
        assert_eq!(maximized, w.global::<Ui>().get_maximized());
        assert_eq!(
            rounded, !maximized,
            "native corners did not follow the window"
        );
        eprintln!(
            "frame verified: native caption disabled, rounded={rounded}, maximized={maximized}"
        );
    }
}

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
    if msg == WM_STYLECHANGING && wp as i32 == GWL_STYLE && lp != 0 {
        (*(lp as *mut STYLESTRUCT)).styleNew &= !CAPTION;
        return 0;
    }
    if msg == WM_NCDESTROY {
        REGION.with(|v| v.set(None));
        OWNER.with(|v| v.take());
        let data = icon(h, "");
        Shell_NotifyIconW(NIM_DELETE, &data);
        RemoveWindowSubclass(h, Some(tray_proc), id);
    }
    let result = DefSubclassProc(h, msg, wp, lp);
    if matches!(msg, WM_SIZE | WM_DPICHANGED) {
        update_region(h);
    }
    result
}
pub(super) fn tray(w: &Shell) {
    let Some(h) = hwnd(w) else { return };
    let ui = w.global::<Ui>();
    let data = icon(h, &ui.get_speed());
    if data.hIcon.is_null() {
        return;
    }
    unsafe {
        if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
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
