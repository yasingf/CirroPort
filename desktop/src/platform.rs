//! Only the native integration layer needs window handles.
use super::*;
use slint::winit_030::{winit::window::ResizeDirection, WinitWindowAccessor};
use std::path::Path;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;

pub fn configure(w: &Shell) {
    #[cfg(target_os = "macos")]
    mac::bind_panels(w);
    let weak = w.as_weak();
    w.global::<Ui>().on_window_action(move |key| {
        let Some(w) = weak.upgrade() else { return };
        let window = w.window();
        match key.as_str() {
            "drag" => {
                window.with_winit_window(|native| native.drag_window());
            }
            "min" => window.set_minimized(true),
            "max" => window.set_maximized(!window.is_maximized()),
            "close"
                if w.global::<Ui>().get_switches().row_data(0) == Some(true)
                    && w.global::<Ui>().get_tray() =>
            {
                window.with_winit_window(|native| native.set_visible(false));
            }
            "close" | "exit" => {
                let _ = slint::quit_event_loop();
            }
            edge if !window.is_maximized() => {
                let direction = match edge {
                    "nw" => ResizeDirection::NorthWest,
                    "n" => ResizeDirection::North,
                    "ne" => ResizeDirection::NorthEast,
                    "w" => ResizeDirection::West,
                    "e" => ResizeDirection::East,
                    "sw" => ResizeDirection::SouthWest,
                    "s" => ResizeDirection::South,
                    "se" => ResizeDirection::SouthEast,
                    _ => return,
                };
                window.with_winit_window(|native| native.drag_resize_window(direction));
            }
            _ => (),
        }
    });
    // The native window is created lazily. Set up the frame exactly when its
    // handle becomes available, including on a slow first launch.
    let weak = w.as_weak();
    #[cfg(windows)]
    slint::spawn_local(async move {
        let Some(w) = weak.upgrade() else { return };
        if w.window().winit_window().await.is_ok() && windows::frame(&w) {
            backdrop(&w);
            windows::tray(&w);
        }
    })
    .expect("Slint event loop must be initialized on the main thread");
    #[cfg(not(windows))]
    slint::Timer::single_shot(std::time::Duration::from_millis(80), move || {
        if let Some(w) = weak.upgrade() {
            backdrop(&w);
            #[cfg(target_os = "macos")]
            mac::tray(&w);
        }
    });
}
pub fn backdrop(w: &Shell) {
    #[cfg(windows)]
    windows::backdrop(w);
    #[cfg(target_os = "macos")]
    mac::backdrop(w);
    #[cfg(not(any(windows, target_os = "macos")))]
    w.global::<CirroTheme>().set_native_glass(false);
}
pub fn update_speed(w: &Shell) {
    if !w.global::<Ui>().get_tray() {
        return;
    }
    #[cfg(windows)]
    windows::speed(w);
    #[cfg(target_os = "macos")]
    mac::speed(w);
}
#[cfg(any(windows, target_os = "macos"))]
fn reopen(w: &Shell) {
    w.window().with_winit_window(|native| {
        native.set_visible(true);
        native.set_minimized(false);
        native.focus_window();
    });
    let ui = w.global::<Ui>();
    if !ui.get_locked() && !ui.get_login() && ui.get_modal() == 0 {
        ui.set_overlay(3);
    }
}
pub fn reveal(path: &Path) -> bool {
    let name = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(name).arg(path).spawn().is_ok()
}

#[cfg(debug_assertions)]
pub fn capture(w: &Shell, dir: String) {
    // Only non-sensitive fixture data is eligible for automated visual checks.
    if !w.global::<Ui>().get_demo() {
        return;
    }
    let w = w.as_weak();
    for (idx, (page, group)) in [
        (0, 0),
        (7, 0),
        (7, 2),
        (4, 0),
        (5, 0),
        (6, 0),
        (3, 0),
        (0, 1),
        (0, 2),
        (7, 1),
        (7, 1),
        (0, 0),
        (0, 0),
        (0, 0),
        (-1, 0),
        (7, 0),
        (0, 0),
        (7, 4),
        (7, 5),
        (0, 0),
        (0, 0),
        (0, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let weak = w.clone();
        let dest = PathBuf::from(&dir);
        slint::Timer::single_shot(
            std::time::Duration::from_millis(1100 + 1480 * idx as u64),
            move || {
                let Some(w) = weak.upgrade() else { return };
                let ui = w.global::<Ui>();
                if !ui.get_demo() {
                    return;
                }
                #[cfg(windows)]
                if idx == 4 || idx == 5 {
                    w.window().set_maximized(idx == 4);
                }
                if idx == 6 {
                    w.window().set_size(slint::LogicalSize::new(980., 610.));
                }
                if idx == 7 {
                    w.window().set_size(slint::LogicalSize::new(1186., 670.));
                }
                if idx == 15 {
                    ui.invoke_command("escape".into());
                }
                if page < 0 {
                    ui.invoke_command("escape".into());
                    ui.invoke_command("login".into());
                } else {
                    ui.invoke_navigate(page);
                    if page == 7 {
                        ui.set_settings(group);
                    }
                    if page == 0 {
                        ui.set_view(group);
                    }
                    if page == 3 {
                        ui.set_view(0);
                    }
                }
                if idx == 10 {
                    ui.set_quota_failed(true);
                    ui.set_quota("获取失败".into());
                    ui.set_capacity(0.);
                }
                if matches!(idx, 8 | 11 | 12 | 13 | 16 | 19..=21) {
                    let temp = w.as_weak();
                    slint::Timer::single_shot(std::time::Duration::from_millis(220), move || {
                        let Some(w) = temp.upgrade() else { return };
                        let ui = w.global::<Ui>();
                        if !ui.get_demo() {
                            return;
                        }
                        if idx == 16 {
                            ui.invoke_activate(1);
                        } else if idx == 8 {
                            ui.invoke_select(0, false, false, false);
                        } else if idx == 12 {
                            ui.invoke_command("share".into());
                        } else if idx == 13 || idx >= 19 {
                            ui.invoke_activate(0);
                            let weak = w.as_weak();
                            slint::Timer::single_shot(
                                std::time::Duration::from_millis(165),
                                move || {
                                    if let Some(w) = weak.upgrade() {
                                        if w.global::<Ui>().get_demo() {
                                            let kind = match idx {
                                                19 => "image",
                                                20 => "docx",
                                                21 => "pdf",
                                                _ => "text",
                                            };
                                            if let Some(row) =
                                                w.get_files().iter().position(|f| f.kind == kind)
                                            {
                                                w.global::<Ui>().invoke_activate(row as i32);
                                            }
                                        }
                                    }
                                },
                            );
                        } else {
                            ui.invoke_command("download".into());
                        }
                    });
                }
                if idx >= 19 {
                    let theme = w.global::<CirroTheme>();
                    theme.set_appearance(if idx == 19 { 1 } else { 0 });
                    theme.set_palette_index(if idx == 19 { 2 } else { 0 });
                }
                if idx == 2 {
                    w.global::<CirroTheme>().set_appearance(1);
                    w.global::<CirroTheme>().set_palette_index(2);
                }
                if idx == 4 {
                    w.global::<CirroTheme>().set_appearance(0);
                    w.global::<CirroTheme>().set_palette_index(1);
                }
                let weak = w.as_weak();
                let delay = if idx == 21 { 2600 } else { 875 };
                slint::Timer::single_shot(std::time::Duration::from_millis(delay), move || {
                    let Some(w) = weak.upgrade() else { return };
                    if !w.global::<Ui>().get_demo()
                        || w.global::<Ui>().get_configure_lock()
                        || w.global::<Ui>().get_auth() != 0
                    {
                        return;
                    }
                    #[cfg(windows)]
                    if matches!(idx, 0 | 4 | 5 | 6 | 7) {
                        windows::verify_frame(&w);
                    }
                    if let Ok(buf) = w.window().take_snapshot() {
                        let _ = image::save_buffer(
                            dest.join(format!("view{idx}.png")),
                            buf.as_bytes(),
                            buf.width(),
                            buf.height(),
                            image::ColorType::Rgba8,
                        );
                    }
                    if idx == 21 {
                        let _ = slint::quit_event_loop();
                    }
                });
            },
        );
    }
}
