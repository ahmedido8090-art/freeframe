//! Keeps one wallpaper window per screen in line with the settings, pauses it
//! when nobody can see it and unloads it completely while a game runs.

use crate::config::{Config, Wallpaper};
use crate::engine::Status;
use crate::media::{self, Audio, Cpu, Playing};
use crate::{bar, cards, desktop, win, switcher, accent, inject};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

#[derive(serde::Serialize, Clone)]
struct Tick {
    paused: bool,
    /// cursor on this screen, 0..1, or -1 when elsewhere
    x: f32,
    y: f32,
    down: bool,
    audio: Vec<f32>,
    cpu: u32,
    ram: u32,
    playing: Option<Playing>,
}

pub struct Handle {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl Handle {
    /// Removes the wallpaper windows before the app exits.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        for _ in 0..100 {
            if self.done.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        desktop::repaint();
    }
}

fn walls(app: &AppHandle) -> Vec<(String, WebviewWindow)> {
    let mut v: Vec<_> = app.webview_windows().into_iter().filter(|(l, _)| l.starts_with("wall-")).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

fn close_all(app: &AppHandle) {
    let open = walls(app);
    if !open.is_empty() {
        for (_, w) in open {
            let _ = w.destroy();
        }
        desktop::repaint();
    }
}

fn create(app: &AppHandle, index: usize, screen: crate::geometry::Rect) -> tauri::Result<()> {
    let w = WebviewWindowBuilder::new(app, format!("wall-{index}"), WebviewUrl::App("wall.html".into()))
        .title("Freeframe wallpaper")
        .decorations(false)
        .shadow(false)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        // Shown off-screen first: showing rewrites a window's styles, so it has
        // to happen before the window is moved into the desktop.
        .position(-32000.0, -32000.0)
        .build()?;
    let handle = w.clone();
    app.run_on_main_thread(move || {
        let attached = handle.hwnd().is_ok_and(|h| desktop::attach(win::hwnd(h.0 as isize), screen));
        // never leave a stray full-screen window on top of the user's work
        if !attached {
            let _ = handle.destroy();
        }
    })
}

/// True when a maximized or fullscreen window hides this screen.
fn covered(m: windows::Win32::Graphics::Gdi::HMONITOR) -> bool {
    win::app_windows().into_iter().any(|h| win::maximized(h) && !win::minimized(h) && win::monitor_of(h) == m)
        || (win::monitor_of(win::foreground()) == m && win::is_fullscreen(win::foreground()))
}

pub fn minute_of_day() -> u16 {
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    now.wHour * 60 + now.wMinute
}

pub fn start(app: AppHandle, cfg: Arc<Mutex<Config>>, status: Arc<Mutex<Status>>) -> Handle {
    let (stop, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let handle = Handle { stop: stop.clone(), done: done.clone() };
    std::thread::spawn(move || {
        let audio = Audio::start();
        let mut cpu = Cpu::default();
        let mut sent: Vec<Wallpaper> = vec![];
        let (mut load, mut ram, mut playing, mut hidden) = (0, 0, None, vec![]);
        let mut slow = Instant::now() - Duration::from_secs(5);
        let mut cards_at = slow;
        let mut checked = slow;
        let mut retry_after = slow;
        let mut rotated = Instant::now();
        let mut seen = Instant::now();
        let mut last_ticks: Vec<(String, Instant)> = vec![];
        while !stop.load(Ordering::Relaxed) {
            let (wall, game, manual) = {
                let c = cfg.lock().unwrap();
                let s = status.lock().unwrap();
                (c.wallpaper.clone(), s.game, s.paused && s.reason == "paused by you")
            };
            if cards_at.elapsed() >= Duration::from_millis(700) {
                cards_at = Instant::now();
                cards::sync(&app, &cfg, game);
                bar::sync(&app, &cfg, game);
                switcher::sync(&app, &cfg, game);
                let (on, color) = {
                    let c = cfg.lock().unwrap();
                    (c.windows_accent, c.wallpaper.colors[0].clone())
                };
                accent::sync(on, &color);
                inject::set_game(game);
            }
            if !wall.enabled || game {
                audio.listen(false);
                close_all(&app);
                sent.clear();
                std::thread::sleep(Duration::from_millis(400));
                continue;
            }

            if wall.playlist_minutes > 0 && rotated.elapsed() >= Duration::from_secs(wall.playlist_minutes as u64 * 60) {
                rotated = Instant::now();
                crate::next_wallpaper(&app);
            }

            if checked.elapsed() >= Duration::from_millis(700) {
                checked = Instant::now();
                let screens = win::monitors();
                let open = walls(&app);
                let stale = open.iter().any(|(_, w)| {
                    w.is_visible().unwrap_or(false)
                        && !w.hwnd().is_ok_and(|h| desktop::attached(win::hwnd(h.0 as isize)))
                });
                if stale || open.len() > screens.len() {
                    close_all(&app);
                }
                let battery = wall.pause_battery && media::on_battery();
                hidden = screens.iter().map(|&m| battery || (wall.pause_covered && covered(m))).collect();
                if !hidden.iter().all(|&h| h) {
                    seen = Instant::now();
                }
                // hidden for a while: give the memory back until someone can see it.
                // Not on battery, where the desktop is in view and would lose its wallpaper
                let unload = wall.unload_hidden && !battery && seen.elapsed() > Duration::from_secs(20);
                if unload {
                    close_all(&app);
                    sent.clear();
                    retry_after = Instant::now() - Duration::from_secs(10);
                } else if !stale && walls(&app).len() < screens.len() && retry_after.elapsed() > Duration::from_secs(5) {
                    for (i, &m) in screens.iter().enumerate() {
                        if app.get_webview_window(&format!("wall-{i}")).is_none() {
                            let _ = create(&app, i, win::work_area(m).1);
                        }
                    }
                    retry_after = Instant::now();
                    sent.clear();
                }
                for (_, w) in walls(&app) {
                    if let Ok(h) = w.hwnd() {
                        desktop::keep_below_icons(win::hwnd(h.0 as isize));
                    }
                }
            }

            let paused_all = manual || hidden.iter().all(|&h| h);
            let wants = |k: &str| wall.widgets.iter().any(|w| w.kind == k);
            // movement on still pictures may want the music or the mouse too
            let pulse = wall.motion.pulse;
            audio.listen(!paused_all && (wall.audio || pulse || wants("visualizer")));
            if slow.elapsed() >= Duration::from_secs(1) {
                slow = Instant::now();
                if !paused_all {
                    load = cpu.sample();
                    ram = media::memory_percent();
                    playing = wants("media").then(media::now_playing).flatten();
                }
            }

            let minute = minute_of_day();
            let screens: Vec<Wallpaper> = (0..walls(&app).len() as u8).map(|i| wall.resolve(i, minute)).collect();
            if sent != screens {
                for (i, w) in screens.iter().enumerate() {
                    let _ = app.emit_to(format!("wall-{i}").as_str(), "wall-config", w);
                }
                sent = screens;
            }
            let (cx, cy) = win::cursor();
            let down = unsafe {
                windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) < 0
            };
            let levels = audio.levels.lock().unwrap().to_vec();
            for (i, (label, _)) in walls(&app).iter().enumerate() {
                let Some(&m) = win::monitors().get(i) else { continue };
                let r = win::work_area(m).1;
                let inside = (wall.mouse || wall.motion.depth) && cx >= r.x && cx < r.right() && cy >= r.y && cy < r.bottom();
                let tick = Tick {
                    paused: manual || hidden.get(i).copied().unwrap_or(false),
                    x: if inside { (cx - r.x) as f32 / r.w as f32 } else { -1.0 },
                    y: if inside { (cy - r.y) as f32 / r.h as f32 } else { -1.0 },
                    down: inside && down,
                    audio: levels.clone(),
                    cpu: load,
                    ram,
                    playing: playing.clone(),
                };
                // only send news; a heartbeat covers a page that just loaded
                let text = serde_json::to_string(&tick).unwrap_or_default();
                if last_ticks.len() <= i {
                    last_ticks.resize(i + 1, (String::new(), Instant::now()));
                }
                if last_ticks[i].0 != text || last_ticks[i].1.elapsed() > Duration::from_secs(1) {
                    last_ticks[i] = (text, Instant::now());
                    let _ = app.emit_to(label.as_str(), "wall-tick", tick);
                }
            }
            std::thread::sleep(Duration::from_millis(if paused_all { 500 } else if wall.mouse || wall.audio || pulse || wall.motion.depth || wants("visualizer") { 40 } else { 250 }));
        }
        audio.listen(false);
        close_all(&app);
        done.store(true, Ordering::Relaxed);
    });
    handle
}
