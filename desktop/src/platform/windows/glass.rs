//! A desktop composition visual behind the software-rendered Slint window.
//! A whole-window DWM backdrop can tint pixels outside SetWindowRgn. Attaching
//! a visual to the Slint HWND itself would cover its GDI client pixels.
use super::{set_attribute, Shape};
use ::windows::{
    core::{Error, Interface, Result, HRESULT},
    System::{DispatcherQueue, DispatcherQueueController},
    Win32::{
        Foundation::HWND as TargetHwnd,
        System::WinRT::{
            Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
            DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
        },
    },
    UI::Composition::{Compositor, Desktop::DesktopWindowTarget, SpriteVisual},
};
use std::ptr::null_mut;
use windows_numerics::Vector2;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::{Dwm::*, Gdi::ClientToScreen},
    UI::WindowsAndMessaging::*,
};

// A non-activating, input-transparent surface, never a second taskbar entry.
// Own the handle as soon as it is created so failures during setup are safe.
struct Surface(HWND);

impl Surface {
    fn new() -> Result<Self> {
        let h = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP | WS_DISABLED,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        if h.is_null() {
            return Err(Error::from_thread());
        }
        let surface = Self(h);
        HRESULT(set_attribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, 1)).ok()?;
        set_attribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        Ok(surface)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

pub(super) struct Backdrop {
    visual: SpriteVisual,
    target: DesktopWindowTarget,
    compositor: Compositor,
    surface: Surface,
    shape: Option<Shape>,
    // Keep a dispatcher created by us alive for as long as the visual tree.
    _queue: Option<DispatcherQueueController>,
}

impl Backdrop {
    pub(super) fn new() -> Result<Self> {
        let queue = if DispatcherQueue::GetForCurrentThread().is_ok() {
            None
        } else {
            let options = DispatcherQueueOptions {
                dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            };
            Some(unsafe { CreateDispatcherQueueController(options)? })
        };

        let surface = Surface::new()?;
        let compositor = Compositor::new()?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { interop.CreateDesktopWindowTarget(TargetHwnd(surface.0), false)? };
        let visual = compositor.CreateSpriteVisual()?;
        target.SetRoot(&visual)?;
        Ok(Self {
            visual,
            target,
            compositor,
            surface,
            shape: None,
            _queue: queue,
        })
    }

    pub(super) fn material(&self, mica: bool) -> Result<()> {
        let brush = if mica {
            self.compositor.TryCreateBlurredWallpaperBackdropBrush()?
        } else {
            self.compositor.CreateHostBackdropBrush()?
        };
        self.visual.SetBrush(&brush)
    }

    pub(super) fn align(&mut self, h: HWND, shape: Shape) -> Result<()> {
        // Position follows the client, not the invisible resize border that
        // Windows adds outside the work area when a window is maximized.
        unsafe {
            if IsIconic(h) != 0 || IsWindowVisible(h) == 0 {
                ShowWindow(self.surface.0, SW_HIDE);
                return Ok(());
            }
        }
        if self.shape != Some(shape) {
            let r = shape.diameter as f32 * 0.5;
            let radius = Vector2 { X: r, Y: r };
            let size = Vector2 {
                X: shape.width as f32,
                Y: shape.height as f32,
            };
            let clip = self.compositor.CreateRectangleClipWithSidesAndRadius(
                0., 0., size.X, size.Y, radius, radius, radius, radius,
            )?;
            self.visual.SetClip(&clip)?;
            self.visual.SetSize(size)?;
            self.shape = Some(shape);
        }
        let mut origin = POINT::default();
        unsafe {
            if ClientToScreen(h, &mut origin) == 0
                || SetWindowPos(
                    self.surface.0,
                    h,
                    origin.x,
                    origin.y,
                    shape.width,
                    shape.height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ) == 0
            {
                return Err(Error::from_thread());
            }
        }
        Ok(())
    }

    #[cfg(debug_assertions)]
    pub(super) fn verify(&self, h: HWND, shape: Shape) {
        use ::windows::UI::Composition::RectangleClip;
        let clip: RectangleClip = self.visual.Clip().unwrap().cast().unwrap();
        let size = self.visual.Size().unwrap();
        let radius = shape.diameter as f32 / 2.;
        for corner in [
            clip.TopLeftRadius(),
            clip.TopRightRadius(),
            clip.BottomLeftRadius(),
            clip.BottomRightRadius(),
        ] {
            let v = corner.unwrap();
            assert_eq!((v.X, v.Y), (radius, radius));
        }
        assert_eq!((size.X as i32, size.Y as i32), (shape.width, shape.height));
        unsafe {
            let mut origin = POINT::default();
            let mut rect = windows_sys::Win32::Foundation::RECT::default();
            assert_ne!(ClientToScreen(h, &mut origin), 0);
            assert_ne!(GetWindowRect(self.surface.0, &mut rect), 0);
            assert_eq!(
                (
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top
                ),
                (origin.x, origin.y, shape.width, shape.height)
            );
        }
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        let _ = self.target.Close();
    }
}
