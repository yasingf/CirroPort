use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::{c_char, c_void, CString};
extern "C" {
    fn cp_material(view: *mut c_void, dark: bool) -> bool;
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
pub(super) fn backdrop(w: &Shell) {
    let t = w.global::<CirroTheme>();
    w.window().with_winit_window(|native| {
        if let Ok(handle) = native.window_handle() {
            if let RawWindowHandle::AppKit(h) = handle.as_raw() {
                // The borrowed view stays alive throughout this main-thread AppKit call.
                unsafe {
                    t.set_reduce_motion(cp_reduce_motion());
                    t.set_native_glass(cp_material(h.ns_view.as_ptr(), t.get_dark()));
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
