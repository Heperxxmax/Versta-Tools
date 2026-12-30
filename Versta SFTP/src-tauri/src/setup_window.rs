use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{LogicalSize, PhysicalPosition, PhysicalSize, State, WebviewWindow};

pub struct SetupWindow {
    active: AtomicBool,
    clip_corners: bool,
    animation: tokio::sync::Mutex<()>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Bounds {
    origin: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
}

impl Bounds {
    fn current(window: &WebviewWindow) -> tauri::Result<Self> {
        Ok(Self {
            origin: window.outer_position()?,
            size: window.outer_size()?,
        })
    }

    fn work_area(window: &WebviewWindow) -> tauri::Result<(Self, f64)> {
        let monitor = match window.current_monitor()? {
            Some(monitor) => Some(monitor),
            None => window.primary_monitor()?,
        };
        match monitor {
            Some(monitor) => {
                let area = monitor.work_area();
                Ok((
                    Self {
                        origin: area.position,
                        size: area.size,
                    },
                    monitor.scale_factor(),
                ))
            }
            None => Ok((Self::current(window)?, window.scale_factor()?)),
        }
    }

    fn centered(self, width: u32, height: u32) -> Self {
        let width = width.min(self.size.width);
        let height = height.min(self.size.height);
        Self {
            origin: PhysicalPosition::new(
                self.origin.x + ((self.size.width - width) / 2) as i32,
                self.origin.y + ((self.size.height - height) / 2) as i32,
            ),
            size: PhysicalSize::new(width, height),
        }
    }

    fn interpolate(self, target: Self, progress: f64) -> Self {
        let lerp = |from: f64, to: f64| (from + (to - from) * progress).round();
        Self {
            origin: PhysicalPosition::new(
                lerp(self.origin.x.into(), target.origin.x.into()) as i32,
                lerp(self.origin.y.into(), target.origin.y.into()) as i32,
            ),
            size: PhysicalSize::new(
                lerp(self.size.width.into(), target.size.width.into()) as u32,
                lerp(self.size.height.into(), target.size.height.into()) as u32,
            ),
        }
    }
}

pub fn initialize(window: &WebviewWindow, needs_setup: bool) -> tauri::Result<SetupWindow> {
    let mut clip_corners = false;
    if needs_setup {
        window.set_decorations(false)?;
        window.set_resizable(false)?;
        clip_corners = platform::enable_rounding(window)?;
        let (area, scale) = Bounds::work_area(window)?;
        let width = ((f64::from(area.size.width) * 0.88).min(1400.0 * scale)) as u32;
        let height = ((f64::from(area.size.height) * 0.88).min(900.0 * scale)) as u32;
        platform::set_bounds(window, area.centered(width, height), scale, clip_corners)?;
    } else {
        show_workspace(window, false)?;
    }
    window.show()?;
    Ok(SetupWindow {
        active: AtomicBool::new(needs_setup),
        clip_corners,
        animation: tokio::sync::Mutex::new(()),
    })
}

fn show_workspace(window: &WebviewWindow, had_setup_region: bool) -> tauri::Result<()> {
    window.set_decorations(!cfg!(windows))?;
    window.set_resizable(true)?;
    window.set_min_size(Some(LogicalSize::new(900.0, 600.0)))?;
    platform::restore_workspace_frame(window, had_setup_region)?;
    apply_workspace_theme(window, &crate::theme_get())?;
    window.maximize()
}

pub fn apply_workspace_theme(window: &WebviewWindow, theme_id: &str) -> tauri::Result<()> {
    let light = matches!(
        theme_id,
        "white" | "sand" | "light" | "cloud" | "solarized-light" | "github-light" | "daylight"
    );
    platform::apply_workspace_colors(window, light)
}

#[tauri::command]
pub fn setup_requested_on_launch(setup: State<'_, SetupWindow>) -> bool {
    setup.active.load(Ordering::Acquire)
}

#[tauri::command]
pub fn drag_setup_window(
    window: WebviewWindow,
    setup: State<'_, SetupWindow>,
) -> Result<(), String> {
    if setup.active.load(Ordering::Acquire) {
        window.start_dragging().map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub async fn resize_setup_window(
    window: WebviewWindow,
    setup: State<'_, SetupWindow>,
    finishing: bool,
    reduced_motion: bool,
) -> Result<(), String> {
    let _animation = setup.animation.lock().await;
    if !setup.active.load(Ordering::Acquire) {
        return Ok(());
    }
    let result = animate(&window, finishing, reduced_motion, setup.clip_corners).await;
    if finishing {
        let ui_window = window.clone();
        let had_setup_region = setup.clip_corners;
        let (send, receive) = tokio::sync::oneshot::channel();
        window
            .run_on_main_thread(move || {
                let _ = send.send(show_workspace(&ui_window, had_setup_region));
            })
            .map_err(|error| error.to_string())?;
        let restore = receive.await.map_err(|error| error.to_string())?;
        if restore.is_ok() {
            setup.active.store(false, Ordering::Release);
        }
        return result.and(restore).map_err(|error| error.to_string());
    }
    result.map_err(|error| error.to_string())
}

async fn animate(
    window: &WebviewWindow,
    finishing: bool,
    reduced_motion: bool,
    clip_corners: bool,
) -> tauri::Result<()> {
    let (area, scale) = Bounds::work_area(window)?;
    let start = Bounds::current(window)?;
    let target = if finishing {
        area
    } else {
        area.centered(
            ((640.0 * scale).round() as u32).min(start.size.width),
            ((600.0 * scale).round() as u32).min(start.size.height),
        )
    };
    if reduced_motion || start == target {
        return platform::set_bounds(window, target, scale, clip_corners);
    }
    let duration = Duration::from_millis(if finishing { 1480 } else { 1780 });
    let window = window.clone();
    tokio::task::spawn_blocking(move || {
        platform::animate_bounds(&window, start, target, duration, scale, clip_corners)
    })
    .await
    .map_err(std::io::Error::other)?
}

fn animate_frames(
    start: Bounds,
    target: Bounds,
    duration: Duration,
    mut set_bounds: impl FnMut(Bounds) -> tauri::Result<()>,
    mut wait_for_frame: impl FnMut(),
) -> tauri::Result<()> {
    let started = Instant::now();
    let mut previous = start;
    loop {
        let progress = started.elapsed().as_secs_f64() / duration.as_secs_f64();
        if progress >= 1.0 {
            break;
        }
        let eased = (1.0 - (std::f64::consts::PI * progress).cos()) / 2.0;
        let bounds = start.interpolate(target, eased);
        if bounds != previous {
            set_bounds(bounds)?;
            previous = bounds;
        }
        wait_for_frame();
    }
    if previous != target {
        set_bounds(target)?;
    }
    Ok(())
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{ffi::c_void, io, mem::size_of_val, ptr::null_mut};
    use windows_sys::Win32::UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetClientRect, IsIconic, SetWindowPos, SIZE_MINIMIZED, SWP_NOACTIVATE, SWP_NOZORDER,
            WM_NCDESTROY, WM_SIZE,
        },
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::{
            Dwm::{
                DwmFlush, DwmSetWindowAttribute, DWMNCRP_ENABLED, DWMWA_BORDER_COLOR,
                DWMWA_CAPTION_COLOR, DWMWA_NCRENDERING_POLICY, DWMWA_TEXT_COLOR,
                DWMWINDOWATTRIBUTE,
            },
            Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn},
        },
    };

    const SETUP_RESIZE_SUBCLASS: usize = 1;
    const DWM_BORDER_NONE: u32 = 0xFFFF_FFFE;

    pub fn enable_rounding(window: &WebviewWindow) -> tauri::Result<bool> {
        // The undecorated shadow adds a visible top line. Round the actual
        // window bounds separately so the outline can stay disabled.
        window.set_shadow(false)?;
        set_dwm_attribute(window.hwnd()?.0, DWMWA_BORDER_COLOR, DWM_BORDER_NONE);
        Ok(true)
    }

    pub fn restore_workspace_frame(
        window: &WebviewWindow,
        had_setup_region: bool,
    ) -> tauri::Result<()> {
        window.set_shadow(true)?;
        let hwnd = window.hwnd()?.0;
        if had_setup_region && unsafe { SetWindowRgn(hwnd, null_mut(), 1) } == 0 {
            log::warn!("Could not clear the setup window region");
        }
        set_dwm_attribute(hwnd, DWMWA_NCRENDERING_POLICY, DWMNCRP_ENABLED as u32);
        set_dwm_attribute(hwnd, DWMWA_BORDER_COLOR, DWM_BORDER_NONE);
        Ok(())
    }

    pub fn apply_workspace_colors(window: &WebviewWindow, light: bool) -> tauri::Result<()> {
        window.set_theme(Some(if light {
            tauri::Theme::Light
        } else {
            tauri::Theme::Dark
        }))?;
        let hwnd = window.hwnd()?.0;
        // DWM colors are COLORREF values (0x00BBGGRR).
        let (caption, text) = if light {
            (0x00E7EDEF, 0x00202729)
        } else {
            (0x000C0C0C, 0x00F7F7F7)
        };
        set_dwm_attribute(hwnd, DWMWA_CAPTION_COLOR, caption);
        set_dwm_attribute(hwnd, DWMWA_TEXT_COLOR, text);
        Ok(())
    }

    fn set_dwm_attribute(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) {
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute as u32,
                (&value as *const u32).cast::<c_void>(),
                size_of_val(&value) as u32,
            );
        }
    }

    pub fn set_bounds(
        window: &WebviewWindow,
        bounds: Bounds,
        scale: f64,
        clip_corners: bool,
    ) -> tauri::Result<()> {
        set_native_bounds(window.hwnd()?.0, bounds, scale, clip_corners)
    }

    pub fn animate_bounds(
        window: &WebviewWindow,
        start: Bounds,
        target: Bounds,
        duration: Duration,
        scale: f64,
        clip_corners: bool,
    ) -> tauri::Result<()> {
        let hwnd = window.hwnd()?.0;
        let shrinking =
            target.size.width <= start.size.width && target.size.height <= start.size.height;
        let defer_layout = shrinking && set_layout_deferred(window, true)?;
        let motion = animate_frames(
            start,
            target,
            duration,
            |bounds| set_native_bounds(hwnd, bounds, scale, clip_corners),
            wait_for_frame,
        );
        let restore = if defer_layout {
            set_layout_deferred(window, false).map(|_| ())
        } else {
            Ok(())
        };
        motion.and(restore)
    }

    fn set_layout_deferred(window: &WebviewWindow, deferred: bool) -> tauri::Result<bool> {
        let ui_window = window.clone();
        let (send, receive) = std::sync::mpsc::channel();
        // The helper must be installed and removed on the thread that owns the HWND.
        window.run_on_main_thread(move || {
            let result = ui_window.hwnd().and_then(|handle| unsafe {
                let hwnd = handle.0;
                if deferred {
                    return Ok(SetWindowSubclass(
                        hwnd,
                        Some(defer_resize),
                        SETUP_RESIZE_SUBCLASS,
                        0,
                    ) != 0);
                }
                if RemoveWindowSubclass(hwnd, Some(defer_resize), SETUP_RESIZE_SUBCLASS) == 0 {
                    return Err(
                        io::Error::other("Could not resume resizing the setup WebView").into(),
                    );
                }
                let mut client = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if IsIconic(hwnd) == 0 && GetClientRect(hwnd, &mut client) != 0 {
                    ui_window.as_ref().set_size(PhysicalSize::new(
                        (client.right - client.left) as u32,
                        (client.bottom - client.top) as u32,
                    ))?;
                }
                Ok(true)
            });
            let _ = send.send(result);
        })?;
        receive.recv().map_err(io::Error::other)?
    }

    unsafe extern "system" fn defer_resize(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        id: usize,
        _data: usize,
    ) -> LRESULT {
        // Wry resizes WebView2 on WM_SIZE. Let the native frame move freely and
        // update the viewport once with the final client size.
        if message == WM_SIZE && wparam != SIZE_MINIMIZED as WPARAM {
            return 0;
        }
        unsafe {
            if message == WM_NCDESTROY {
                RemoveWindowSubclass(hwnd, Some(defer_resize), id);
            }
            DefSubclassProc(hwnd, message, wparam, lparam)
        }
    }

    fn wait_for_frame() {
        let started = Instant::now();
        if unsafe { DwmFlush() } < 0 || started.elapsed() < Duration::from_millis(1) {
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    fn set_region(hwnd: HWND, bounds: Bounds, diameter: i32) -> tauri::Result<()> {
        let region = unsafe {
            CreateRoundRectRgn(
                bounds.origin.x,
                bounds.origin.y,
                bounds.origin.x + bounds.size.width as i32,
                bounds.origin.y + bounds.size.height as i32,
                diameter,
                diameter,
            )
        };
        if region.is_null() {
            return Err(io::Error::other("Could not create the setup window region").into());
        }
        if unsafe { SetWindowRgn(hwnd, region, 1) } == 0 {
            // SetWindowRgn transfers ownership only when it succeeds.
            unsafe { DeleteObject(region) };
            return Err(io::Error::other("Could not apply the setup window region").into());
        }
        Ok(())
    }

    fn set_native_bounds(
        hwnd: HWND,
        bounds: Bounds,
        scale: f64,
        clip_corners: bool,
    ) -> tauri::Result<()> {
        let width = bounds.size.width as i32;
        let height = bounds.size.height as i32;
        unsafe {
            if SetWindowPos(
                hwnd,
                null_mut(),
                bounds.origin.x,
                bounds.origin.y,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            ) == 0
            {
                return Err(io::Error::last_os_error().into());
            }
        }
        if clip_corners {
            set_region(
                hwnd,
                Bounds {
                    origin: PhysicalPosition::new(0, 0),
                    size: bounds.size,
                },
                (32.0 * scale).round() as i32,
            )?;
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    pub fn enable_rounding(_window: &WebviewWindow) -> tauri::Result<bool> {
        Ok(false)
    }

    pub fn restore_workspace_frame(
        _window: &WebviewWindow,
        _had_setup_region: bool,
    ) -> tauri::Result<()> {
        Ok(())
    }

    pub fn apply_workspace_colors(_window: &WebviewWindow, _light: bool) -> tauri::Result<()> {
        Ok(())
    }

    pub fn set_bounds(
        window: &WebviewWindow,
        bounds: Bounds,
        _scale: f64,
        _clip_corners: bool,
    ) -> tauri::Result<()> {
        window.set_size(bounds.size)?;
        window.set_position(bounds.origin)
    }

    pub fn animate_bounds(
        window: &WebviewWindow,
        start: Bounds,
        target: Bounds,
        duration: Duration,
        scale: f64,
        clip_corners: bool,
    ) -> tauri::Result<()> {
        animate_frames(
            start,
            target,
            duration,
            |bounds| set_bounds(window, bounds, scale, clip_corners),
            || std::thread::sleep(Duration::from_millis(16)),
        )
    }
}
