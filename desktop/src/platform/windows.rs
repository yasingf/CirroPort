use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::*,
        Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn},
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, Shell::*, WindowsAndMessaging::*},
};

fn hwnd(w: &Shell) -> Option<HWND> {
    w.window()
        .with_winit_window(|win| match win.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
            _ => None,
        })
        .flatten()
}

mod glass;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Shape {
    width: i32,
    height: i32,
    // The client mask and the compositor share this physical diameter.
    diameter: i32,
}

thread_local! {
    static OWNER: RefCell<Option<slint::Weak<Shell>>> = const { RefCell::new(None) };
    static RADIUS: Cell<f32> = const { Cell::new(0.) };
    static REGION: Cell<Option<Shape>> = const { Cell::new(None) };
    static GLASS: RefCell<Option<glass::Backdrop>> = const { RefCell::new(None) };
}

fn set_attribute(h: HWND, key: i32, value: i32) -> i32 {
    unsafe { DwmSetWindowAttribute(h, key as u32, (&value as *const i32).cast(), 4) }
}

pub(super) fn backdrop(w: &Shell) {
    let Some(h) = hwnd(w) else { return };
    let t = w.global::<CirroTheme>();
    set_attribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, t.get_dark() as i32);
    // Never extend a second frame across the custom title bar. The rounded
    // visual supplies the backing material, including during activation.
    set_attribute(h, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
    set_attribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
    set_attribute(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE as i32);

    let result = GLASS.with(|slot| -> ::windows::core::Result<()> {
        let mut slot = slot.borrow_mut();
        let layer = match slot.as_mut() {
            Some(layer) => layer,
            None => slot.insert(glass::Backdrop::new()?),
        };
        layer.material(t.get_material() != 0)?;
        if let Some(shape) = REGION.get() {
            layer.align(h, shape)?;
        }
        Ok(())
    });
    if let Err(_err) = &result {
        GLASS.with(|slot| slot.take());
        #[cfg(debug_assertions)]
        eprintln!("Using in-app material: {_err}");
    }
    t.set_native_glass(result.is_ok());
    let mut enabled = 1i32;
    unsafe {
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

// Keep WS_THICKFRAME for drag-resize. WS_POPUP prevents the implicit frame
// of an overlapped window, including after winit changes window state.
const EDGES: u32 = WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE | WS_EX_DLGMODALFRAME;

fn client_style(style: u32) -> u32 {
    (style | WS_POPUP) & !WS_CAPTION
}

pub(super) fn frame(w: &Shell) -> bool {
    let Some(h) = hwnd(w) else { return false };
    let t = w.global::<CirroTheme>();
    RADIUS.set(t.get_panel_radius() + t.get_inset());
    unsafe {
        if SetWindowSubclass(h, Some(window_proc), 1, 0) == 0 {
            return false;
        }
        OWNER.with(|x| x.replace(Some(w.as_weak())));
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        let extended = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        SetWindowLongW(h, GWL_STYLE, client_style(style) as i32);
        SetWindowLongW(h, GWL_EXSTYLE, (extended & !EDGES) as i32);
        SetWindowPos(
            h,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOACTIVATE
                | SWP_FRAMECHANGED
                | SWP_NOCOPYBITS,
        );
        update_region(h);
    }
    true
}

fn diameter(radius: f32, scale: f32, maximized: bool) -> i32 {
    if maximized {
        0
    } else {
        (radius * 2. * scale).round() as i32
    }
}

unsafe fn update_region(h: HWND) {
    let mut rect = RECT::default();
    if IsIconic(h) != 0 || GetClientRect(h, &mut rect) == 0 {
        return;
    }
    let (width, height) = (rect.right, rect.bottom);
    if width <= 0 || height <= 0 {
        return;
    }
    let zoomed = IsZoomed(h) != 0;
    let scale = std::env::var("SLINT_SCALE_FACTOR")
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|s| s.is_finite() && *s > 0.)
        .unwrap_or_else(|| GetDpiForWindow(h) as f32 / 96.);
    let diameter = diameter(RADIUS.get(), scale, zoomed);
    let shape = Shape {
        width,
        height,
        diameter,
    };
    // SetWindowRgn may synchronously send size messages.
    let old = REGION.replace(Some(shape));
    if old == Some(shape) {
        return;
    }
    if old.is_none_or(|s| (s.diameter == 0) != zoomed) {
        let _ = slint::invoke_from_event_loop(move || {
            OWNER.with(|x| {
                if let Some(w) = x.borrow().as_ref().and_then(|w| w.upgrade()) {
                    w.global::<Ui>().set_maximized(zoomed);
                }
            });
        });
    }
    let region = if zoomed {
        std::ptr::null_mut()
    } else {
        CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter)
    };
    // Only successful SetWindowRgn transfers ownership of the region to Windows.
    if (!zoomed && region.is_null()) || SetWindowRgn(h, region, 1) == 0 {
        if !region.is_null() {
            DeleteObject(region);
        }
        REGION.set(None);
    }
}

// A change of Z-order can send nested window messages while the surface is
// being positioned. Only the outermost handler needs to synchronize it.
fn align_glass(h: HWND) {
    let Some(shape) = REGION.get() else { return };
    GLASS.with(|slot| {
        let Ok(mut state) = slot.try_borrow_mut() else {
            return;
        };
        if let Some(layer) = state.as_mut() {
            if layer.align(h, shape).is_err() {
                let layer = state.take();
                drop(state);
                drop(layer);
                let _ = slint::invoke_from_event_loop(|| {
                    OWNER.with(|owner| {
                        if let Some(w) = owner.borrow().as_ref().and_then(|w| w.upgrade()) {
                            w.global::<CirroTheme>().set_native_glass(false);
                        }
                    })
                });
            }
        }
    });
}

#[cfg(debug_assertions)]
pub(super) fn verify_frame(w: &Shell) {
    use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, GetWindowRgn, PtInRegion};
    let h = hwnd(w).expect("demo HWND");
    let shape = REGION.get().expect("window region");
    if !w.global::<CirroTheme>().get_mac() {
        let width = shape.width as f32 / w.window().scale_factor();
        assert!(w.invoke_draggable(160., 23.));
        assert!(!w.invoke_draggable(width - 29., 23.));
        assert!(!w.invoke_draggable(width - 210., 23.));
        if w.global::<Ui>().get_page() < 6 {
            assert!(!w.invoke_draggable(width / 2., 23.));
        }
    }
    unsafe {
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        assert_eq!(style, client_style(style), "native frame was re-enabled");
        // Windows can add WS_EX_WINDOWEDGE to a resizable popup. Verify
        // the actual non-client inset on every side, including the title bar.
        if IsZoomed(h) == 0 {
            let mut info = WINDOWINFO {
                cbSize: std::mem::size_of::<WINDOWINFO>() as u32,
                ..Default::default()
            };
            assert_ne!(GetWindowInfo(h, &mut info), 0);
            let bounds = |r: RECT| (r.left, r.top, r.right, r.bottom);
            assert_eq!(
                bounds(info.rcClient),
                bounds(info.rcWindow),
                "unexpected non-client inset"
            );
        }
        let region = CreateRectRgn(0, 0, 0, 0);
        let kind = GetWindowRgn(h, region);
        let rounded = kind != 0 && PtInRegion(region, 0, 0) == 0 && PtInRegion(region, 40, 40) != 0;
        DeleteObject(region);
        let zoomed = IsZoomed(h) != 0;
        assert_eq!(zoomed, w.global::<Ui>().get_maximized());
        assert_eq!(rounded, !zoomed);
        let mut mode = DWMSBT_AUTO;
        if DwmGetWindowAttribute(
            h,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            (&mut mode as *mut i32).cast(),
            4,
        ) >= 0
        {
            assert_eq!(mode, DWMSBT_NONE, "unclipped DWM backdrop was restored");
        }
    }
    if w.global::<CirroTheme>().get_native_glass() {
        GLASS.with(|slot| slot.borrow().as_ref().unwrap().verify(h, shape));
    }
    eprintln!(
        "frame verified {}x{}, diameter {}, glass {}",
        shape.width,
        shape.height,
        shape.diameter,
        w.global::<CirroTheme>().get_native_glass()
    );
}

// Standard hit-test results let Windows own the entire drag/resize gesture.
// Use Slint's actual control positions so clicks never fall through the search,
// account and caption buttons at smaller widths.
fn edge_hit_test(x: f32, y: f32, width: f32, height: f32) -> Option<u32> {
    match (x < 14., x >= width - 14., y < 14., y >= height - 14.) {
        (true, _, true, _) => Some(HTTOPLEFT),
        (_, true, true, _) => Some(HTTOPRIGHT),
        (true, _, _, true) => Some(HTBOTTOMLEFT),
        (_, true, _, true) => Some(HTBOTTOMRIGHT),
        _ if x < 5. => Some(HTLEFT),
        _ if x >= width - 5. => Some(HTRIGHT),
        _ if y < 5. => Some(HTTOP),
        _ if y >= height - 5. => Some(HTBOTTOM),
        _ => None,
    }
}

fn hit_test(h: HWND, lp: LPARAM) -> Option<LRESULT> {
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    let mut point = POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    };
    let shape = REGION.get()?;
    if unsafe { ScreenToClient(h, &mut point) } == 0
        || point.x < 0
        || point.y < 0
        || point.x >= shape.width
        || point.y >= shape.height
    {
        return None;
    }
    let w = OWNER.with(|slot| slot.try_borrow().ok()?.as_ref()?.upgrade())?;
    let scale = w.window().scale_factor();
    let (x, y) = (point.x as f32 / scale, point.y as f32 / scale);
    if shape.diameter != 0 {
        if let Some(edge) = edge_hit_test(
            x,
            y,
            shape.width as f32 / scale,
            shape.height as f32 / scale,
        ) {
            return Some(edge as LRESULT);
        }
    }
    w.invoke_draggable(x, y).then_some(HTCAPTION as LRESULT)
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
unsafe extern "system" fn window_proc(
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
    // Keep the resize style for native drag/resize but do not paint its
    // non-client frame over the pixels owned by Slint.
    match msg {
        WM_NCHITTEST => {
            if let Some(result) = hit_test(h, lp) {
                return result;
            }
        }
        WM_NCCALCSIZE if IsZoomed(h) == 0 => return 0,
        WM_NCPAINT => return 0,
        WM_NCACTIVATE => return DefSubclassProc(h, msg, wp, -1),
        WM_STYLECHANGING if lp != 0 => {
            let change = &mut *(lp as *mut STYLESTRUCT);
            if wp as i32 == GWL_STYLE {
                change.styleNew = client_style(change.styleNew);
            }
            if wp as i32 == GWL_EXSTYLE {
                change.styleNew &= !EDGES;
            }
            return 0;
        }
        _ => {}
    }
    if msg == WM_NCDESTROY {
        OWNER.with(|v| v.take());
        REGION.set(None);
        GLASS.with(|v| v.take());
        let data = icon(h, "");
        Shell_NotifyIconW(NIM_DELETE, &data);
        RemoveWindowSubclass(h, Some(window_proc), id);
    }
    let result = DefSubclassProc(h, msg, wp, lp);
    if matches!(msg, WM_SIZE | WM_DPICHANGED | WM_WINDOWPOSCHANGED) {
        update_region(h);
    }
    if matches!(
        msg,
        WM_WINDOWPOSCHANGED | WM_ACTIVATE | WM_SHOWWINDOW | WM_DPICHANGED | WM_SIZE
    ) {
        align_glass(h);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scale_only_once_and_remove_rounding_when_maximized() {
        for (scale, expected) in [(1., 40), (1.25, 50), (1.5, 60), (1.75, 70), (2., 80)] {
            assert_eq!(diameter(20., scale, false), expected);
            assert_eq!(diameter(20., scale, true), 0);
        }
    }

    #[test]
    fn borderless_popup_preserves_native_resizing_and_window_controls() {
        let controls = WS_THICKFRAME | WS_SYSMENU | WS_MAXIMIZEBOX | WS_MINIMIZEBOX;
        let framed = client_style(WS_OVERLAPPEDWINDOW | WS_VISIBLE);
        assert_eq!(framed & WS_CAPTION, 0);
        assert_ne!(framed & WS_POPUP, 0);
        assert_eq!(framed & controls, controls);
        assert_eq!(client_style(framed), framed);
    }

    #[test]
    fn only_corners_and_edges_resize_the_window() {
        for (x, y, expected) in [
            (2., 3., HTTOPLEFT),
            (977., 9., HTTOPRIGHT),
            (8., 609., HTBOTTOMLEFT),
            (971., 609., HTBOTTOMRIGHT),
            (2., 50., HTLEFT),
            (978., 54., HTRIGHT),
            (320., 4., HTTOP),
            (360., 608., HTBOTTOM),
        ] {
            assert_eq!(edge_hit_test(x, y, 980., 610.), Some(expected));
        }
        assert_eq!(edge_hit_test(900., 23., 980., 610.), None);
        assert_eq!(edge_hit_test(5., 90., 980., 610.), None);
    }
}
