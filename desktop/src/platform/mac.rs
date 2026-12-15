use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::{c_char, c_void, CString};
extern "C" {
    fn cp_material(view: *mut c_void, dark: bool) -> bool;
    fn cp_light(view: *mut c_void, dark: bool, red: f32, green: f32, blue: f32);
    fn cp_panel(view: *mut c_void, role: i32, x: f32, y: f32, width: f32, height: f32, radius: f32);
    fn cp_lenses_available() -> bool;
    fn cp_reduce_motion() -> bool;
    fn cp_status(speed: *const c_char, clicked: extern "C" fn());
}
thread_local! {static OWNER:RefCell<Option<slint::Weak<Shell>>>=const{RefCell::new(None)};}
extern "C" fn open_tasks() {
    let _ = slint::invoke_from_event_loop(|| {
        OWNER.with(|owner| {
            if let Some(w) = owner.borrow().as_ref().and_then(|v| v.upgrade()) {
                reopen(&w);
            }
        });
    });
}
pub(super) fn bind_panels(w: &Shell) {
    let weak = w.as_weak();
    w.global::<Ui>()
        .on_native_panel(move |role, x, y, width, height, radius| {
            let Some(shell) = weak.upgrade() else { return };
            shell.window().with_winit_window(|native| {
                let Ok(handle) = native.window_handle() else {
                    return;
                };
                if let RawWindowHandle::AppKit(h) = handle.as_raw() {
                    // The child lives in this view only. AppKit coordinates are logical points.
                    unsafe { cp_panel(h.ns_view.as_ptr(), role, x, y, width, height, radius) };
                }
            });
        });
}

pub(super) fn backdrop(w: &Shell) {
    let t = w.global::<CirroTheme>();
    w.window().with_winit_window(|native| {
        if let Ok(handle) = native.window_handle() {
            if let RawWindowHandle::AppKit(h) = handle.as_raw() {
                // The borrowed view stays alive throughout this main-thread AppKit call.
                unsafe {
                    t.set_reduce_motion(cp_reduce_motion());
                    let view = h.ns_view.as_ptr();
                    let light = t.get_bright().to_argb_f32();
                    let ready = cp_material(view, t.get_dark());
                    t.set_native_glass(ready);
                    t.set_lenses(ready && cp_lenses_available());
                    cp_light(view, t.get_dark(), light.red, light.green, light.blue);
                }
            }
        }
    });
}
pub(super) fn tray(w: &Shell) {
    OWNER.with(|x| x.replace(Some(w.as_weak())));
    w.global::<Ui>().set_tray(true);
    speed(w);
}
pub(super) fn speed(w: &Shell) {
    let label = CString::new(format!("↓ {}", w.global::<Ui>().get_speed())).unwrap();
    unsafe {
        cp_status(label.as_ptr(), open_tasks);
    }
}
