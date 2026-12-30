//! The quick control panel and the dashboard: windows that exist only while open
//! and close when you click away. Also the data behind them and the lyrics.

use crate::{media, web, win, App};
use std::sync::{LazyLock, Mutex};
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};

/// Opens "panel" (bottom right) or "dash" (top middle), or closes it if open.
pub fn toggle(handle: &AppHandle, kind: &'static str) {
    let handle = handle.clone();
    // windows must not be built from inside an event handler
    std::thread::spawn(move || {
        if let Some(w) = handle.get_webview_window(kind) {
            let _ = w.destroy();
            return;
        }
        let (w, h) = if kind == "panel" { (360.0, 520.0) } else { (760.0, 440.0) };
        let built = WebviewWindowBuilder::new(&handle, kind, WebviewUrl::App(format!("{kind}.html").into()))
            .title(format!("Freeframe {kind}"))
            .inner_size(w, h)
            .decorations(false)
            .resizable(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .visible(false)
            .build();
        let Ok(window) = built else { return };
        // on the screen being used
        let (x, y) = win::cursor();
        let (area, _) = win::work_area(win::monitor_at(x, y));
        let scale = window.scale_factor().unwrap_or(1.0);
        let (pw, ph, edge) = ((w * scale) as i32, (h * scale) as i32, (12.0 * scale) as i32);
        let at = if kind == "panel" {
            PhysicalPosition::new(area.right() - pw - edge, area.bottom() - ph - edge)
        } else {
            PhysicalPosition::new(area.x + (area.w - pw) / 2, area.y + edge)
        };
        let _ = window.set_position(at);
        if let Ok(h) = window.hwnd() {
            win::dwm_set(win::hwnd(h.0 as isize), DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
        }
        let _ = window.show();
        let _ = window.set_focus();
        let same = window.clone();
        window.on_window_event(move |e| {
            if let WindowEvent::Focused(false) = e {
                // focus moving from the frame to the page inside also reports this,
                // so look again in a moment before closing
                let same = same.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    if same.hwnd().is_ok_and(|h| win::id(win::foreground()) != h.0 as isize) {
                        let _ = same.destroy();
                    }
                });
            }
        });
    });
}

#[tauri::command]
pub fn close_overlay(window: tauri::WebviewWindow) {
    if matches!(window.label(), "panel" | "dash") {
        let _ = window.destroy();
    }
}

static CPU: LazyLock<Mutex<media::Cpu>> = LazyLock::new(Default::default);

#[tauri::command]
pub async fn panel_state() -> serde_json::Value {
    serde_json::json!({
        "volume": media::volume(),
        "battery": media::battery(),
        "playing": media::now_playing(),
        "cpu": CPU.lock().unwrap().sample(),
        "ram": media::memory_percent(),
        "disk": media::disk(),
    })
}

#[tauri::command]
pub async fn set_volume(percent: u32) {
    media::set_volume(percent);
}

/// Only reachable from the panel's own buttons, never from a hotkey or gesture.
#[tauri::command]
pub fn power(window: tauri::WebviewWindow, what: String) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    if window.label() != "panel" {
        return Err("only the control panel can do this".into());
    }
    let flag = match what.as_str() {
        "lock" => {
            crate::keys::system_action("lock");
            return Ok(());
        }
        "sleep" => {
            unsafe {
                let _ = windows::Win32::System::Power::SetSuspendState(false, false, false);
            }
            return Ok(());
        }
        "restart" => "/r",
        "shutdown" => "/s",
        _ => return Err("unknown".into()),
    };
    let system = std::env::var_os("SystemRoot").ok_or("Windows folder not found")?;
    std::process::Command::new(std::path::Path::new(&system).join("System32\\shutdown.exe"))
        .args([flag, "/t", "0"])
        .creation_flags(0x0800_0000) // no console window
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_settings(window: tauri::WebviewWindow, page: String) {
    let uri = match page.as_str() {
        "wifi" => "ms-settings:network-wifi",
        "bluetooth" => "ms-settings:bluetooth",
        "display" => "ms-settings:display",
        _ => return,
    };
    crate::keys::open(uri);
    close_overlay(window);
}

type Lines = Vec<(u64, String)>;
/// The last song looked up, so each one is only asked about once.
static FOUND: LazyLock<Mutex<(String, Lines)>> = LazyLock::new(Default::default);

#[tauri::command]
pub(crate) async fn lyrics(app: tauri::State<'_, App>) -> Result<serde_json::Value, String> {
    let bar = app.cfg.lock().unwrap().top_bar.clone();
    if !(bar.on && bar.lyrics) {
        return Err("lyrics are switched off".into());
    }
    let Some(song) = media::now_playing().filter(|s| !s.title.is_empty()) else {
        return Ok(serde_json::json!({ "title": "", "lines": [] }));
    };
    let (position, length) = media::position().unwrap_or_default();
    let key = format!("{}\n{}", song.artist, song.title);
    let known = {
        let found = FOUND.lock().unwrap();
        (found.0 == key).then(|| found.1.clone())
    };
    let lines = match known {
        Some(lines) => lines,
        None => {
            let lines = web::lyrics(&song.title, &song.artist, length)?;
            *FOUND.lock().unwrap() = (key, lines.clone());
            lines
        }
    };
    Ok(serde_json::json!({ "title": song.title, "artist": song.artist, "playing": song.playing, "position": position, "lines": lines }))
}
