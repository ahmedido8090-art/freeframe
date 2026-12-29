//! A replacement for Alt+Tab with large live previews. The panel is one of our own
//! windows; Windows draws the previews onto it, as it does for picture-in-picture.

use crate::config::Config;
use crate::{engine, glass, win};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use windows::Win32::Foundation::{LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const LABEL: &str = "switcher";
/// A quick Alt+Tab swaps windows without the panel flashing up.
const SHOW_AFTER: Duration = Duration::from_millis(110);

const CLOSED: u8 = 0;
/// open for as long as Alt is held
const HELD: u8 = 1;
/// opened by a gesture or hotkey; stays until something is picked
const STICKY: u8 = 2;

static MODE: AtomicU8 = AtomicU8::new(CLOSED);

enum Msg {
    Open { back: bool, sticky: bool },
    Step(i32),
    Row(i32),
    Pick(usize),
    Commit,
    Cancel,
}

#[derive(Serialize, Clone)]
pub struct Item {
    title: String,
    /// the tile, in the page's own pixels
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Serialize, Clone, Default)]
pub struct View {
    items: Vec<Item>,
    index: usize,
    sticky: bool,
    theme: serde_json::Value,
}

static VIEW: Mutex<Option<View>> = Mutex::new(None);
static SENDER: OnceLock<Sender<Msg>> = OnceLock::new();
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
static STARTING: AtomicBool = AtomicBool::new(false);

fn send(m: Msg) {
    if let Some(s) = SENDER.get() {
        let _ = s.send(m);
    }
}

pub fn open_sticky() {
    MODE.store(STICKY, Ordering::Relaxed);
    send(Msg::Open { back: false, sticky: true });
}

pub fn pick(index: usize) {
    send(Msg::Pick(index));
}

/// Keys pressed inside the panel, which has focus only when opened to stay.
pub fn key(name: &str) {
    match name {
        "ArrowRight" | "Tab" => send(Msg::Step(1)),
        "ArrowLeft" => send(Msg::Step(-1)),
        "ArrowDown" => send(Msg::Row(1)),
        "ArrowUp" => send(Msg::Row(-1)),
        "Enter" => send(Msg::Commit),
        "Escape" => send(Msg::Cancel),
        _ => {}
    }
}

pub fn view() -> View {
    VIEW.lock().unwrap().clone().unwrap_or_default()
}

// ---------------------------------------------------------------- keyboard

fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let key = VIRTUAL_KEY(k.vkCode as u16);
        let pressed = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let mode = MODE.load(Ordering::Relaxed);
        if pressed && key == VK_TAB && k.flags.contains(LLKHF_ALTDOWN) && !down(VK_CONTROL) {
            if mode == CLOSED {
                MODE.store(HELD, Ordering::Relaxed);
                // or releasing Alt would open the current app's menu
                engine::mask_modifier();
                send(Msg::Open { back: down(VK_SHIFT), sticky: false });
            } else {
                send(Msg::Step(if down(VK_SHIFT) { -1 } else { 1 }));
            }
            return LRESULT(1);
        }
        if mode == HELD {
            if !pressed && matches!(key, VK_LMENU | VK_RMENU | VK_MENU) {
                MODE.store(CLOSED, Ordering::Relaxed);
                send(Msg::Commit);
            } else if pressed {
                let msg = match key {
                    VK_ESCAPE => {
                        MODE.store(CLOSED, Ordering::Relaxed);
                        Some(Msg::Cancel)
                    }
                    VK_RIGHT => Some(Msg::Step(1)),
                    VK_LEFT => Some(Msg::Step(-1)),
                    VK_DOWN => Some(Msg::Row(1)),
                    VK_UP => Some(Msg::Row(-1)),
                    _ => None,
                };
                if let Some(m) = msg {
                    send(m);
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// Takes over Alt+Tab, or gives it back. While off there is no keyboard hook at all.
pub fn keyboard(on: bool) {
    let running = HOOK_THREAD.load(Ordering::SeqCst);
    if on && running == 0 && !STARTING.swap(true, Ordering::SeqCst) {
        let (ready, started) = channel();
        std::thread::spawn(move || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // creates the queue
            let module = GetModuleHandleW(None).map(Into::into).ok();
            let Ok(installed) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module, 0) else {
                let _ = ready.send(0);
                return;
            };
            let _ = ready.send(GetCurrentThreadId());
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
            let _ = UnhookWindowsHookEx(installed);
        });
        HOOK_THREAD.store(started.recv().unwrap_or(0), Ordering::SeqCst);
        STARTING.store(false, Ordering::SeqCst);
    } else if !on && running != 0 {
        HOOK_THREAD.store(0, Ordering::SeqCst);
        let _ = unsafe { PostThreadMessageW(running, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if MODE.swap(CLOSED, Ordering::Relaxed) != CLOSED {
            send(Msg::Cancel);
        }
    }
}

// ---------------------------------------------------------------- layout

/// (tile width, tile height, columns, rows) for `n` windows on a screen this size.
pub fn layout(n: usize, area_w: i32, area_h: i32) -> (i32, i32, usize, usize) {
    let n = n.max(1);
    let mut w = 340;
    loop {
        let h = w * 3 / 4;
        let cols = (((area_w * 9 / 10) / w).max(1) as usize).min(n);
        let rows = n.div_ceil(cols);
        if rows as i32 * h <= area_h * 85 / 100 || w <= 160 {
            return (w, h, cols, rows);
        }
        w -= 20;
    }
}

const PAD: i32 = 12;
const TITLE: i32 = 30;

struct Open {
    windows: Vec<isize>,
    index: usize,
    cols: usize,
    thumbs: Vec<isize>,
    show_at: Option<Instant>,
    sticky: bool,
}

fn title(h: windows::Win32::Foundation::HWND) -> String {
    let mut buf = [0u16; 160];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The windows Alt+Tab would offer, the front one first.
fn candidates() -> Vec<isize> {
    let me = std::process::id();
    win::app_windows()
        .into_iter()
        // of our own windows only the settings window belongs here
        .filter(|&h| win::pid(h) != me || title(h) == "Freeframe")
        .filter(|&h| !title(h).is_empty())
        .map(win::id)
        .collect()
}

fn make_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Some(w);
    }
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("tabs.html".into()))
        .title("Freeframe switcher")
        .inner_size(400.0, 300.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .visible(false)
        .build()
        .ok()
}

fn hwnd_of(app: &AppHandle) -> Option<windows::Win32::Foundation::HWND> {
    app.get_webview_window(LABEL).and_then(|w| w.hwnd().ok()).map(|h| win::hwnd(h.0 as isize))
}

fn hide(app: &AppHandle, open: Open) {
    for t in open.thumbs {
        let _ = unsafe { DwmUnregisterThumbnail(t) };
    }
    if let Some(h) = hwnd_of(app) {
        let _ = unsafe { ShowWindow(h, SW_HIDE) };
    }
    *VIEW.lock().unwrap() = None;
}

fn begin(app: &AppHandle, cfg: &Config, back: bool, sticky: bool) -> Option<Open> {
    let mut windows = candidates();
    if windows.is_empty() {
        return None;
    }
    // always-on-top windows are listed first, but Alt+Tab starts from the one in use
    let front = win::id(win::foreground());
    if let Some(i) = windows.iter().position(|&w| w == front) {
        windows[..=i].rotate_right(1);
    }
    let n = windows.len();
    let index = match (windows[0] == front && n > 1, back) {
        (_, true) => n - 1,
        (true, false) => 1,
        _ => 0,
    };
    let window = make_window(app)?;
    let h = window.hwnd().ok().map(|h| win::hwnd(h.0 as isize))?;
    let (cx, cy) = win::cursor();
    let (area, _) = win::work_area(win::monitor_at(cx, cy));
    // move there first: the screen it is on decides its scaling
    let _ = unsafe { SetWindowPos(h, None, area.x, area.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
    let scale = window.scale_factor().unwrap_or(1.0);
    let logical = |v: i32| (v as f64 / scale).round() as i32;
    let (tw, th, cols, rows) = layout(n, logical(area.w), logical(area.h));
    let (pw, ph) = (cols as i32 * tw + PAD * 2, rows as i32 * th + PAD * 2);
    let physical = |v: i32| (v as f64 * scale).round() as i32;

    let items = windows
        .iter()
        .enumerate()
        .map(|(i, &id)| Item {
            title: title(win::hwnd(id)),
            x: (PAD + (i % cols) as i32 * tw) as f64,
            y: (PAD + (i / cols) as i32 * th) as f64,
            w: tw as f64,
            h: th as f64,
        })
        .collect();
    let view = View {
        items,
        index,
        sticky,
        theme: serde_json::json!({ "theme": cfg.app_theme, "style": glass::style(cfg),
            "colors": cfg.wallpaper.colors, "match": cfg.match_wallpaper }),
    };
    *VIEW.lock().unwrap() = Some(view.clone());

    glass::apply(h, glass::style(cfg) == "glass", glass::dark(cfg), true);
    let (w, ht) = (physical(pw), physical(ph));
    let _ = unsafe {
        SetWindowPos(h, None, area.x + (area.w - w) / 2, area.y + (area.h - ht) / 2, w, ht, SWP_NOZORDER | SWP_NOACTIVATE)
    };
    let _ = app.emit_to(LABEL, "switcher", view);

    let mut thumbs = vec![];
    for (i, &id) in windows.iter().enumerate() {
        let Ok(t) = (unsafe { DwmRegisterThumbnail(h, win::hwnd(id)) }) else { continue };
        let inner = (tw - 20, th - TITLE - 16);
        let size = unsafe { DwmQueryThumbnailSourceSize(t) }.map(|s| (s.cx.max(1), s.cy.max(1))).unwrap_or((16, 9));
        let k = (inner.0 as f64 / size.0 as f64).min(inner.1 as f64 / size.1 as f64);
        let (dw, dh) = ((size.0 as f64 * k) as i32, (size.1 as f64 * k) as i32);
        let x = PAD + (i % cols) as i32 * tw + 10 + (inner.0 - dw) / 2;
        let y = PAD + (i / cols) as i32 * th + TITLE + 6 + (inner.1 - dh) / 2;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
            rcDestination: RECT { left: physical(x), top: physical(y), right: physical(x + dw), bottom: physical(y + dh) },
            fVisible: true.into(),
            ..Default::default()
        };
        let _ = unsafe { DwmUpdateThumbnailProperties(t, &props) };
        thumbs.push(t);
    }
    Some(Open { windows, index, cols, thumbs, show_at: Some(Instant::now() + if sticky { Duration::ZERO } else { SHOW_AFTER }), sticky })
}

fn reveal(app: &AppHandle, open: &mut Open) {
    open.show_at = None;
    let Some(h) = hwnd_of(app) else { return };
    let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    if open.sticky {
        unsafe { SwitchToThisWindow(h, true) };
    }
}

fn select(app: &AppHandle, open: &mut Open, index: usize) {
    open.index = index;
    if let Some(v) = VIEW.lock().unwrap().as_mut() {
        v.index = index;
    }
    let _ = app.emit_to(LABEL, "switcher-index", index);
}

fn go_to(id: isize) {
    let h = win::hwnd(id);
    if win::minimized(h) {
        let _ = unsafe { ShowWindow(h, SW_RESTORE) };
    }
    // Windows only lets the program that sent the last input choose the front window
    engine::mask_modifier();
    if !unsafe { SetForegroundWindow(h) }.as_bool() || win::foreground() != h {
        unsafe { SwitchToThisWindow(h, true) };
    }
}

/// Starts the worker that owns the panel. Call once.
pub fn init(app: AppHandle, cfg: Arc<Mutex<Config>>) {
    let (tx, rx) = channel();
    if SENDER.set(tx).is_err() {
        return;
    }
    std::thread::spawn(move || {
        let mut open: Option<Open> = None;
        loop {
            let wait = open.as_ref().and_then(|o| o.show_at).map(|at| at.saturating_duration_since(Instant::now()));
            let msg = match wait {
                Some(w) => match rx.recv_timeout(w) {
                    Ok(m) => m,
                    Err(RecvTimeoutError::Timeout) => {
                        if let Some(o) = open.as_mut() {
                            reveal(&app, o);
                        }
                        continue;
                    }
                    Err(_) => return,
                },
                None => match rx.recv() {
                    Ok(m) => m,
                    Err(_) => return,
                },
            };
            match msg {
                Msg::Open { back, sticky } => {
                    if let Some(o) = open.take() {
                        hide(&app, o);
                    }
                    let now = cfg.lock().unwrap().clone();
                    open = begin(&app, &now, back, sticky);
                    if open.is_none() {
                        MODE.store(CLOSED, Ordering::Relaxed);
                    }
                }
                Msg::Step(d) => {
                    if let Some(o) = open.as_mut() {
                        let n = o.windows.len() as i32;
                        let next = (o.index as i32 + d).rem_euclid(n) as usize;
                        select(&app, o, next);
                    }
                }
                Msg::Row(d) => {
                    if let Some(o) = open.as_mut() {
                        let next = o.index as i32 + d * o.cols as i32;
                        if next >= 0 && (next as usize) < o.windows.len() {
                            select(&app, o, next as usize);
                        }
                    }
                }
                Msg::Pick(i) => {
                    if let Some(o) = open.take() {
                        MODE.store(CLOSED, Ordering::Relaxed);
                        let id = o.windows.get(i).copied();
                        hide(&app, o);
                        if let Some(id) = id {
                            go_to(id);
                        }
                    }
                }
                Msg::Commit => {
                    MODE.store(CLOSED, Ordering::Relaxed);
                    if let Some(o) = open.take() {
                        let id = o.windows.get(o.index).copied();
                        hide(&app, o);
                        if let Some(id) = id {
                            go_to(id);
                        }
                    }
                }
                Msg::Cancel => {
                    MODE.store(CLOSED, Ordering::Relaxed);
                    if let Some(o) = open.take() {
                        hide(&app, o);
                    }
                }
            }
        }
    });
}

/// Keeps the panel ready while the switcher is on, so it appears at once.
pub fn sync(app: &AppHandle, cfg: &Arc<Mutex<Config>>, game: bool) {
    let on = cfg.lock().unwrap().switcher;
    if game {
        if MODE.load(Ordering::Relaxed) != CLOSED {
            send(Msg::Cancel);
        } else if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.destroy();
        }
    } else if on && app.get_webview_window(LABEL).is_none() {
        let _ = make_window(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_fit_the_screen() {
        for n in [1, 4, 9, 20, 40] {
            let (w, h, cols, rows) = layout(n, 1920, 1040);
            assert!(cols * rows >= n);
            assert!(cols as i32 * w <= 1920, "{n}");
            assert!(rows as i32 * h <= 1040, "{n}");
        }
        assert_eq!(layout(3, 1920, 1040).2, 3, "one row while it fits");
    }
}
