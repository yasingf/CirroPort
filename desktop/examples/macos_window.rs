//! Interactive macOS regression check. Run on a logged-in Mac with
//! cargo run -p cirroport --locked --release --example macos_window
//! No account or download controller is created.
#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("This check requires a macOS desktop session.");
}

#[cfg(target_os = "macos")]
fn main() {
    use cirroport::{CirroTheme, Shell};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::{
        winit::{dpi::LogicalSize, window::CursorIcon},
        WinitWindowAccessor,
    };
    use slint::ComponentHandle;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    unsafe extern "C" {
        fn cp_material(view: *mut c_void, dark: bool) -> bool;
        fn cp_frame_has_alpha(view: *mut c_void) -> bool;
        fn cp_panel(view: *mut c_void, role: i32, x: f32, y: f32, w: f32, h: f32, radius: f32);
    }

    let window = Shell::new().unwrap();
    window.global::<CirroTheme>().set_mac(true);
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    let done = std::rc::Rc::new(std::cell::Cell::new(false));
    let completed = done.clone();
    let mut first_view = None;
    let mut tick = 0;
    let start = Instant::now();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(300),
        move || {
            assert!(start.elapsed() < Duration::from_secs(30), "winit timed out");
            let shell = weak.unwrap();
            shell.window().with_winit_window(|native| {
                let view = || {
                    let RawWindowHandle::AppKit(handle) = native.window_handle().unwrap().as_raw()
                    else {
                        panic!("expected an AppKit window")
                    };
                    handle.ns_view
                };
                let original = *first_view.get_or_insert(view());
                if matches!(tick, 0 | 4 | 8) {
                    // The handle is borrowed only during this main-thread callback.
                    assert_eq!(view(), original);
                    let theme = shell.global::<CirroTheme>();
                    theme.set_appearance(if tick == 4 { 1 } else { 0 });
                    assert!(unsafe { cp_material(view().as_ptr(), tick == 4) });
                    theme.set_native_glass(true);
                    let width = if tick == 4 { 0. } else { 240. };
                    unsafe { cp_panel(view().as_ptr(), 0, 10., 10., width, 580., 14.) };
                }
                if tick > 0 {
                    assert!(
                        unsafe { cp_frame_has_alpha(view().as_ptr()) },
                        "lost alpha at tick {tick}"
                    );
                }
                assert_eq!(view(), original, "material replaced the winit view");
                native.set_cursor(
                    [CursorIcon::Pointer, CursorIcon::Text, CursorIcon::Default][tick % 3],
                );
                if matches!(tick, 2 | 6) {
                    let _ = native.request_inner_size(LogicalSize::new(
                        1000. + tick as f64 * 38.,
                        624. + tick as f64 * 20.,
                    ));
                }
                tick += 1;
                if tick == 12 {
                    completed.set(true);
                    eprintln!("Passed macOS alpha, material, cursor and resize checks");
                    slint::quit_event_loop().unwrap();
                }
            });
        },
    );
    window.run().unwrap();
    assert!(done.get(), "window closed early");
}
