//! Clickable desktop widgets: small windows that stay behind every other window.

use crate::config::Config;
use crate::glass;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use windows::core::w;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetWindowLongPtrW, GWLP_HWNDPARENT};

/// (kind, width, height)
const KINDS: &[(&str, f64, f64)] = &[("music", 300.0, 132.0), ("weather", 300.0, 176.0), ("calendar", 300.0, 340.0)];

fn create(app: &AppHandle, kind: &str, w: f64, h: f64, x: i32, y: i32) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, format!("card-{kind}"), WebviewUrl::App(format!("card.html#{kind}").into()))
        .title(format!("Freeframe {kind}"))
        .inner_size(w, h)
        .position(x as f64, y as f64)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_bottom(true)
        .focused(false)
        .build()?;
    // owned by the desktop, so "show desktop" leaves it in place
    if let (Ok(h), Ok(desktop)) = (window.hwnd(), unsafe { FindWindowW(w!("Progman"), None) }) {
        unsafe {
            SetWindowLongPtrW(crate::win::hwnd(h.0 as isize), GWLP_HWNDPARENT, desktop.0 as isize);
        }
    }
    Ok(())
}

/// Opens and closes widgets to match the settings, and remembers where they were dragged.
pub fn sync(app: &AppHandle, cfg: &Arc<Mutex<Config>>, game: bool) {
    let (cards, glassy, dark) = {
        let c = cfg.lock().unwrap();
        (c.cards.clone(), glass::style(&c) == "glass", glass::dark(&c))
    };
    for &(kind, w, h) in KINDS {
        let card = cards.get(kind);
        let open = app.get_webview_window(&format!("card-{kind}"));
        match (card.on && !game, open) {
            (true, None) => {
                let _ = create(app, kind, w, h, card.x, card.y);
            }
            (false, Some(window)) => {
                if let Ok(h) = window.hwnd() {
                    glass::forget(crate::win::hwnd(h.0 as isize));
                }
                let _ = window.destroy();
            }
            (true, Some(window)) => {
                if let Ok(h) = window.hwnd() {
                    let h = crate::win::hwnd(h.0 as isize);
                    glass::apply(h, glassy, dark, true);
                    crate::win::strip_title_bar(h);
                }
                let (Ok(at), Ok(scale)) = (window.outer_position(), window.scale_factor()) else { continue };
                let at = at.to_logical::<i32>(scale);
                if (at.x, at.y) != (card.x, card.y) && at.x > -30000 {
                    let mut c = cfg.lock().unwrap();
                    let stored = c.cards.get_mut(kind);
                    (stored.x, stored.y) = (at.x, at.y);
                    let _ = crate::config::save(&c);
                }
            }
            (false, None) => {}
        }
    }
}
