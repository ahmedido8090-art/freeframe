//! The top bar: two small windows (the pill and system status), so the space
//! around them stays clickable. No injection.

use crate::config::Config;
use crate::{glass, media, win};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};
use windows::core::w;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PARTS: [&str; 2] = ["mid", "right"];
const EDGE: f64 = 8.0;
const TOP: f64 = 6.0;

/// Sizes the islands asked for, in logical pixels.
static SIZES: LazyLock<Mutex<HashMap<String, (f64, f64)>>> = LazyLock::new(Default::default);
static BUILT_ALWAYS: AtomicBool = AtomicBool::new(false);
/// The window holding the reserved strip at the top, and that strip's height.
static RESERVED: AtomicIsize = AtomicIsize::new(0);
static RESERVED_HEIGHT: AtomicU32 = AtomicU32::new(0);
static CPU: LazyLock<Mutex<media::Cpu>> = LazyLock::new(Default::default);

fn label(part: &str) -> String {
    format!("bar-{part}")
}

fn create(app: &AppHandle, part: &str, always: bool, height: f64) -> tauri::Result<()> {
    let builder = WebviewWindowBuilder::new(app, label(part), WebviewUrl::App(format!("bar.html#{part}").into()))
        .title(format!("Freeframe bar {part}"))
        .inner_size(240.0, height)
        .position(-32000.0, -32000.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .focused(false);
    let window = if always { builder.always_on_top(true) } else { builder.always_on_bottom(true) }.build()?;
    if let Ok(h) = window.hwnd() {
        let h = win::hwnd(h.0 as isize);
        // the islands draw their own edge, so no Windows border
        win::dwm_set(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        if !always {
            // owned by the desktop, so "show desktop" leaves it in place
            if let Ok(desktop) = unsafe { FindWindowW(w!("Progman"), None) } {
                unsafe { SetWindowLongPtrW(h, GWLP_HWNDPARENT, desktop.0 as isize) };
            }
        }
    }
    Ok(())
}

fn appbar_data(window: isize) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: win::hwnd(window), uCallbackMessage: WM_USER + 60, ..Default::default() }
}

/// Gives the strip at the top back to maximized windows.
pub fn unreserve() {
    let window = RESERVED.swap(0, Ordering::Relaxed);
    if window != 0 {
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut appbar_data(window)) };
    }
}

/// Asks Windows to keep maximized windows below the bar.
fn reserve(window: isize, height: u32) {
    if RESERVED.load(Ordering::Relaxed) == window && RESERVED_HEIGHT.load(Ordering::Relaxed) == height {
        return;
    }
    unreserve();
    let (_, full) = win::work_area(win::monitor_at(0, 0));
    let mut data = appbar_data(window);
    unsafe {
        if SHAppBarMessage(ABM_NEW, &mut data) == 0 {
            return;
        }
        data.uEdge = ABE_TOP;
        data.rc = windows::Win32::Foundation::RECT { left: full.x, top: full.y, right: full.right(), bottom: full.y + height as i32 };
        SHAppBarMessage(ABM_QUERYPOS, &mut data);
        data.rc.bottom = data.rc.top + height as i32;
        SHAppBarMessage(ABM_SETPOS, &mut data);
    }
    RESERVED.store(window, Ordering::Relaxed);
    RESERVED_HEIGHT.store(height, Ordering::Relaxed);
}

fn remove(app: &AppHandle) {
    unreserve();
    for part in PARTS {
        if let Some(w) = app.get_webview_window(&label(part)) {
            if let Ok(h) = w.hwnd() {
                glass::forget(win::hwnd(h.0 as isize));
            }
            let _ = w.destroy();
        }
    }
}

/// Puts each island in its place on the primary screen.
fn place(app: &AppHandle) {
    let (_, full) = win::work_area(win::monitor_at(0, 0));
    for part in PARTS {
        let Some(window) = app.get_webview_window(&label(part)) else { continue };
        let Some(&(width, height)) = SIZES.lock().unwrap().get(part) else { continue };
        let Ok(scale) = window.scale_factor() else { continue };
        let (w, h) = ((width * scale).round() as i32, (height * scale).round() as i32);
        let edge = (EDGE * scale) as i32;
        let x = match part {
            "mid" => full.x + (full.w - w) / 2,
            _ => full.right() - w - edge,
        };
        let y = full.y + (TOP * scale) as i32;
        if window.inner_size().is_ok_and(|s| s.width as i32 != w || s.height as i32 != h) {
            let _ = window.set_size(LogicalSize::new(width, height));
        }
        if window.outer_position().is_ok_and(|p| p.x != x || p.y != y) {
            let _ = window.set_position(PhysicalPosition::new(x, y));
        }
    }
}

fn fullscreen_in_front() -> bool {
    let fg = win::foreground();
    win::pid(fg) != std::process::id() && win::is_fullscreen(fg) && win::monitor_of(fg) == win::monitor_at(0, 0)
}

/// Keeps the bar matching the settings. Called a few times a second.
pub fn sync(app: &AppHandle, cfg: &Arc<Mutex<Config>>, game: bool) {
    let bar = cfg.lock().unwrap().top_bar.clone();
    if !bar.on || game {
        return remove(app);
    }
    // a window cannot switch between "above everything" and "behind everything" cleanly
    if BUILT_ALWAYS.swap(bar.always, Ordering::Relaxed) != bar.always {
        return remove(app);
    }
    let hidden = fullscreen_in_front();
    for part in PARTS {
        let Some(window) = app.get_webview_window(&label(part)) else {
            let _ = create(app, part, bar.always, bar.height as f64);
            continue;
        };
        if window.is_visible().is_ok_and(|v| v == hidden) {
            let _ = if hidden { window.hide() } else { window.show() };
        }
        if let Ok(h) = window.hwnd() {
            // never take focus from the app being used; stay out of Alt+Tab
            let h = win::hwnd(h.0 as isize);
            let want = win::ex_style(h) | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0;
            if win::ex_style(h) != want {
                win::set_ex_style(h, want);
            }
        }
    }
    match app.get_webview_window(&label("mid")).and_then(|w| Some((w.hwnd().ok()?, w.scale_factor().ok()?))) {
        Some((h, scale)) if bar.always => reserve(h.0 as isize, ((bar.height as f64 + TOP * 2.0) * scale) as u32),
        _ => unreserve(),
    }
    place(app);
    let (on, dark) = {
        let c = cfg.lock().unwrap();
        (glass::style(&c) == "glass", glass::dark(&c))
    };
    for part in PARTS {
        if let Some(h) = app.get_webview_window(&label(part)).and_then(|w| w.hwnd().ok()) {
            let h = win::hwnd(h.0 as isize);
            glass::apply(h, on, dark, true);
            win::strip_title_bar(h);
        }
    }
}

/// An island changed size (it grew or shrank around its content).
pub fn resize(app: &AppHandle, label: &str, width: f64, height: f64) {
    if let Some(part) = label.strip_prefix("bar-") {
        SIZES.lock().unwrap().insert(part.to_string(), (width.clamp(40.0, 620.0), height.clamp(20.0, 360.0)));
        place(app);
    }
}

// ---------------------------------------------------------------- what it shows

/// Only what the asking island displays is looked up.
pub fn state(part: &str, cfg: &Config) -> serde_json::Value {
    let mut out = serde_json::json!({
        "height": cfg.top_bar.height,
        "opacity": cfg.top_bar.opacity,
        "stats": cfg.top_bar.stats,
        "theme": cfg.app_theme,
        "style": glass::style(cfg),
        "colors": cfg.wallpaper.colors,
        "match": cfg.match_wallpaper,
    });
    match part {
        "mid" => {
            out["playing"] = serde_json::to_value(media::now_playing()).unwrap_or_default();
            out["volume"] = serde_json::to_value(media::volume()).unwrap_or_default();
        }
        _ => {
            out["cpu"] = CPU.lock().unwrap().sample().into();
            out["ram"] = media::memory_percent().into();
            out["volume"] = serde_json::to_value(media::volume()).unwrap_or_default();
            out["battery"] = serde_json::to_value(media::battery()).unwrap_or_default();
        }
    }
    out
}
