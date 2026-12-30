pub mod accent;
pub mod bar;
pub mod cards;
pub mod config;
pub mod desktop;
pub mod keys;
pub mod library;
pub mod overlay;
pub mod ribbon;
pub mod media;
pub mod pip;
pub mod sound;
pub mod wallpaper;
pub mod web;
pub mod engine;
pub mod geometry;
pub mod glass;
pub mod inject;
pub mod guard;
pub mod looks;
pub mod steam;
pub mod switcher;
pub mod theme;
pub mod taskbar;
pub mod win;

use config::Config;
use engine::{Command, Engine, Event};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

pub(crate) struct App {
    cfg: Arc<Mutex<Config>>,
    engine: Engine,
    wall: std::sync::OnceLock<wallpaper::Handle>,
}

/// Lets the wallpaper page read exactly the file the user picked, nothing else.
fn allow_wallpaper_file(handle: &AppHandle, c: &Config) {
    let picks = c.wallpaper.screens.iter().chain(&c.wallpaper.schedule).map(|p| &p.file);
    for file in picks.chain([&c.wallpaper.file]).filter(|f| !f.is_empty()) {
        let _ = handle.asset_protocol_scope().allow_file(file);
    }
}

/// Only one of us draws: turning ours on, or switching the hand-off off, stops
/// Wallpaper Engine. It is left alone if we never asked it for anything.
fn settle_engine(was_handed_off: bool, c: &mut Config) {
    if c.wallpaper.enabled {
        c.wallpaper.handed_off = false;
    }
    if was_handed_off && !c.wallpaper.handed_off {
        steam::stop_engine();
    }
}

/// Changes settings from the Rust side and tells everyone.
fn change(handle: &AppHandle, edit: impl FnOnce(&mut Config)) {
    let Some(app) = handle.try_state::<App>() else { return };
    let mut cur = app.cfg.lock().unwrap();
    let handed_off = cur.wallpaper.handed_off;
    edit(&mut cur);
    settle_engine(handed_off, &mut cur);
    let _ = config::save(&cur);
    app.engine.send(Command::Config(Box::new(cur.clone())));
    let _ = handle.emit_to("main", "config", cur.clone());
}

pub fn next_wallpaper(handle: &AppHandle) {
    change(handle, |c| {
        let w = &mut c.wallpaper;
        let mut list: Vec<String> = w.favourites.iter().filter(|f| SCENES.contains(&f.as_str())).cloned().collect();
        if list.is_empty() {
            list = SCENES.iter().map(|s| s.to_string()).collect();
        }
        let next = list.iter().position(|s| *s == w.scene).map_or(0, |i| (i + 1) % list.len());
        w.scene = list[next].clone();
    });
}

/// Built-in scenes; must match ui/shaders.js.
pub const SCENES: &[&str] = &[
    "aurora", "synthwave", "starfield", "nebula", "plasma", "ocean", "lava", "matrix", "rain", "snow",
    "sakura", "fireflies", "galaxy", "hexpulse", "ripples", "topo", "cells", "city", "mountains", "spectrum",
    "bokeh", "flow", "tunnel", "circuit",
];

fn open_picker_window(handle: &AppHandle) {
    let handle = handle.clone();
    // windows must not be built from inside a synchronous handler
    std::thread::spawn(move || {
        if let Some(w) = handle.get_webview_window("picker") {
            // the same shortcut closes it again
            let _ = if w.is_focused().unwrap_or(false) { w.destroy() } else { w.set_focus() };
            return;
        }
        let built = tauri::WebviewWindowBuilder::new(&handle, "picker", tauri::WebviewUrl::App("picker.html".into()))
            .title("Freeframe wallpapers")
            .fullscreen(true)
            .decorations(false)
            .always_on_top(true)
            .build();
        if let Ok(w) = built {
            let _ = w.set_focus();
        }
    });
}

#[tauri::command]
fn open_picker(handle: AppHandle) {
    open_picker_window(&handle);
}

#[tauri::command]
fn close_picker(handle: AppHandle) {
    if let Some(w) = handle.get_webview_window("picker") {
        let _ = w.destroy();
    }
}

fn allow_items(handle: &AppHandle, items: &[library::Item]) {
    let scope = handle.asset_protocol_scope();
    for i in items {
        let _ = scope.allow_file(&i.path);
        if !i.thumb.is_empty() {
            let _ = scope.allow_file(&i.thumb);
        }
    }
}

#[tauri::command]
async fn library(handle: AppHandle) -> Vec<library::Item> {
    let folder = handle.state::<App>().cfg.lock().unwrap().wallpaper.folder.clone();
    let items = library::list(&folder);
    allow_items(&handle, &items);
    items
}

#[tauri::command]
async fn pick_folder(handle: AppHandle) -> Option<Vec<library::Item>> {
    let path = handle.dialog().file().blocking_pick_folder()?.into_path().ok()?;
    change(&handle, |c| c.wallpaper.folder = path.display().to_string());
    Some(library(handle).await)
}

#[tauri::command]
async fn wallhaven_search(query: String, sort: String, page: u32) -> Result<Vec<library::Item>, String> {
    library::wallhaven(&query, &sort, page)
}

fn usable_colors(item: &library::Item) -> Option<[String; 3]> {
    (item.colors.len() == 3 && item.colors.iter().all(|c| looks::colorref(c).is_some()))
        .then(|| std::array::from_fn(|i| item.colors[i].clone()))
}

#[tauri::command]
async fn apply_wallpaper(handle: AppHandle, item: library::Item) -> Result<(), String> {
    if item.kind == "engine" {
        // Wallpaper Engine draws this one; get out of its way
        steam::show_in_engine(std::path::Path::new(&item.path))?;
        let colors = usable_colors(&item);
        change(&handle, |c| {
            c.wallpaper.enabled = false;
            c.wallpaper.handed_off = true;
            if let Some(colors) = colors {
                c.wallpaper.colors = colors;
            }
        });
        return Ok(());
    }
    let (scene, file) = match item.source.as_str() {
        "builtin" if SCENES.contains(&item.id.as_str()) => (item.id.clone(), None),
        "wallhaven" => ("image".into(), Some(library::download(&item.path)?.display().to_string())),
        _ => {
            let kind = library::kind_of(std::path::Path::new(&item.path)).ok_or("not a picture or video")?;
            (kind.into(), Some(item.path.clone()))
        }
    };
    if let Some(f) = &file {
        let _ = handle.asset_protocol_scope().allow_file(f);
    }
    let colors = usable_colors(&item);
    change(&handle, |c| {
        c.wallpaper.handed_off = false;
        c.wallpaper.enabled = true;
        c.wallpaper.scene = scene;
        if let Some(f) = file {
            c.wallpaper.file = f;
        }
        if let Some(colors) = colors {
            c.wallpaper.colors = colors;
        }
    });
    Ok(())
}

#[tauri::command]
fn set_favourites(handle: AppHandle, favourites: Vec<String>) {
    change(&handle, |c| c.wallpaper.favourites = favourites);
}

#[tauri::command]
fn get_wallpaper(app: State<App>) -> config::Wallpaper {
    app.cfg.lock().unwrap().wallpaper.clone()
}

/// What the wallpaper window asking should show right now.
#[tauri::command]
fn wallpaper_for(window: tauri::WebviewWindow, app: State<App>) -> config::Wallpaper {
    let screen = window.label().strip_prefix("wall-").and_then(|n| n.parse().ok()).unwrap_or(0);
    app.cfg.lock().unwrap().wallpaper.resolve(screen, wallpaper::minute_of_day())
}

#[tauri::command]
fn screens() -> Vec<String> {
    win::monitors()
        .into_iter()
        .map(|m| {
            let r = win::work_area(m).1;
            format!("{}x{}", r.w, r.h)
        })
        .collect()
}

#[tauri::command]
fn taskbar_switches() -> std::collections::HashMap<&'static str, u32> {
    taskbar::switches()
}

#[tauri::command]
fn set_taskbar_switch(name: String, value: u32) -> Result<(), String> {
    taskbar::set_switch(&name, value)
}

#[tauri::command]
fn get_cards(app: State<App>) -> config::Cards {
    app.cfg.lock().unwrap().cards.clone()
}

#[tauri::command]
fn set_events(handle: AppHandle, events: Vec<config::Event>) {
    change(&handle, |c| c.cards.calendar.events = events);
}

#[tauri::command]
async fn bar_state(app: State<'_, App>, part: String) -> Result<serde_json::Value, String> {
    let cfg = app.cfg.lock().unwrap().clone();
    Ok(bar::state(&part, &cfg))
}

#[tauri::command]
async fn bar_size(window: tauri::WebviewWindow, width: f64, height: f64) {
    bar::resize(window.app_handle(), window.label(), width, height);
}

/// Makes the settings window really see-through (blurred) or solid again.
#[tauri::command]
fn window_glass(window: tauri::WebviewWindow, on: bool, dark: bool) {
    if let Ok(h) = window.hwnd() {
        glass::apply(win::hwnd(h.0 as isize), on, dark, false);
    }
}

#[tauri::command]
fn switcher_view() -> switcher::View {
    switcher::view()
}

#[tauri::command]
fn switcher_pick(index: usize) {
    switcher::pick(index);
}

#[tauri::command]
fn switcher_key(key: String) {
    switcher::key(&key);
}

#[tauri::command]
async fn export_theme(handle: AppHandle) -> Result<bool, String> {
    let chosen = handle.dialog().file().add_filter("Freeframe theme", &["fftheme"])
        .set_file_name("my-look.fftheme").blocking_save_file();
    let Some(path) = chosen.and_then(|p| p.into_path().ok()) else { return Ok(false) };
    let look = theme::Theme::of(&handle.state::<App>().cfg.lock().unwrap());
    let text = serde_json::to_string_pretty(&look).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command]
async fn import_theme(handle: AppHandle) -> Result<bool, String> {
    let chosen = handle.dialog().file().add_filter("Freeframe theme", &["fftheme"]).blocking_pick_file();
    let Some(path) = chosen.and_then(|p| p.into_path().ok()) else { return Ok(false) };
    if std::fs::metadata(&path).map_err(|e| e.to_string())?.len() > 100_000 {
        return Err("This is not a Freeframe theme".into());
    }
    let look = theme::Theme::read(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)?;
    change(&handle, |c| look.apply(c));
    Ok(true)
}

/// The "Try" buttons: plays even while sounds are switched off.
#[tauri::command]
fn try_sound(mut sounds: config::Sounds, kind: String) {
    sounds.on = true;
    (sounds.snap, sounds.maximize, sounds.minimize, sounds.close, sounds.swipe) = (true, true, true, true, true);
    sound::play(&sounds, &kind);
}

#[tauri::command]
fn deep_problem() -> String {
    inject::problem()
}

#[tauri::command]
fn on_battery() -> bool {
    media::on_battery()
}

/// The look every one of our windows shares.
#[tauri::command]
async fn theme(app: State<'_, App>) -> Result<serde_json::Value, String> {
    let c = app.cfg.lock().unwrap().clone();
    Ok(serde_json::json!({ "theme": c.app_theme, "style": glass::style(&c), "colors": c.wallpaper.colors, "match": c.match_wallpaper }))
}

#[tauri::command]
async fn now_playing() -> Option<media::Playing> {
    media::now_playing()
}

#[tauri::command]
async fn find_city(name: String) -> Result<Vec<web::Place>, String> {
    web::find_city(&name)
}

#[tauri::command]
async fn weather(lat: f64, lon: f64, fahrenheit: bool) -> Result<serde_json::Value, String> {
    web::weather(lat, lon, fahrenheit)
}

#[tauri::command]
async fn check_update() -> Result<Option<web::Update>, String> {
    web::check_update()
}

/// Installed by our installer, as opposed to run from a build folder.
fn installed() -> bool {
    std::env::current_exe().is_ok_and(|e| e.with_file_name("uninstall.exe").exists())
}

/// Downloads the newest installer, puts the desktop back, then lets the
/// installer replace the program and start it again.
#[tauri::command]
async fn install_update(handle: AppHandle) -> Result<(), String> {
    web::check_update()?.ok_or("you already have the newest version")?;
    let installer = web::download_installer()?;
    // off the async runtime: closing the wallpaper needs the event loop
    std::thread::spawn(move || {
        stop(&handle);
        let mut setup = std::process::Command::new(installer);
        setup.args(["/P", "/R"]);
        if installed() {
            setup.arg("/UPDATE");
        }
        match setup.spawn() {
            Ok(_) => handle.exit(0),
            Err(_) => handle.restart(),
        }
    });
    Ok(())
}

#[tauri::command]
fn open_release() {
    if !web::REPOSITORY.is_empty() {
        keys::open(&format!("https://github.com/{}/releases/latest", web::REPOSITORY));
    }
}

#[tauri::command]
fn app_info() -> (&'static str, &'static str) {
    (env!("CARGO_PKG_VERSION"), web::REPOSITORY)
}

/// Undoes everything left on the desktop; also used by the uninstaller.
pub fn restore_everything() {
    looks::Looks::recover();
    ribbon::recover();
    taskbar::restore();
    desktop::show_icons(true);
    accent::restore();
    inject::shutdown();
}

/// Opens a file picker. `kind`: image, video, web, shader, program.
#[tauri::command]
async fn pick_file(handle: AppHandle, kind: String) -> Option<String> {
    let (name, types): (&str, &[&str]) = match kind.as_str() {
        "image" => ("Images and GIFs", &["png", "jpg", "jpeg", "gif", "webp", "bmp"]),
        "video" => ("Videos", &["mp4", "webm", "mkv", "mov"]),
        "web" => ("Web pages", &["html", "htm"]),
        "shader" => ("Shaders", &["glsl", "frag", "txt"]),
        "sound" => ("WAV sounds", &["wav"]),
        _ => ("Programs and shortcuts", &["exe", "lnk", "bat", "url"]),
    };
    let path = handle.dialog().file().add_filter(name, types).blocking_pick_file()?.into_path().ok()?;
    let _ = handle.asset_protocol_scope().allow_file(&path);
    Some(path.display().to_string())
}

#[tauri::command]
async fn export_settings(handle: AppHandle) -> Result<bool, String> {
    let chosen = handle.dialog().file().add_filter("Freeframe settings", &["json"])
        .set_file_name("freeframe-settings.json").blocking_save_file();
    let Some(path) = chosen.and_then(|p| p.into_path().ok()) else { return Ok(false) };
    let text = serde_json::to_string_pretty(&*handle.state::<App>().cfg.lock().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command]
async fn import_settings(handle: AppHandle) -> Result<bool, String> {
    let chosen = handle.dialog().file().add_filter("Freeframe settings", &["json"]).blocking_pick_file();
    let Some(path) = chosen.and_then(|p| p.into_path().ok()) else { return Ok(false) };
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut new: Config = serde_json::from_str(&text).map_err(|e| format!("not a settings file: {e}"))?;
    new.strip_programs();
    change(&handle, |c| *c = new);
    Ok(true)
}

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

#[tauri::command]
fn get_config(app: State<App>) -> Config {
    app.cfg.lock().unwrap().clone()
}

#[tauri::command]
fn set_config(handle: AppHandle, app: State<App>, config: Config) -> Result<(), String> {
    allow_wallpaper_file(&handle, &config);
    let mut cur = app.cfg.lock().unwrap();
    let mut config = config;
    settle_engine(cur.wallpaper.handed_off, &mut config);
    config::save(&config)?;
    *cur = config.clone();
    app.engine.send(Command::Config(Box::new(config)));
    Ok(())
}

#[tauri::command]
fn default_config() -> Config {
    Config::default()
}

#[tauri::command]
fn status(app: State<App>) -> engine::Status {
    app.engine.status.lock().unwrap().clone()
}

#[tauri::command]
fn set_paused(app: State<App>, paused: bool) {
    app.engine.send(Command::SetPaused(paused));
}

#[tauri::command]
fn restore_all(app: State<App>) {
    app.engine.send(Command::RestoreAll);
}

/// Runs a window action from the command palette: hide ourselves first so the
/// action lands on the window the user was working in.
#[tauri::command]
fn run_action(handle: AppHandle, app: State<App>, action: String) {
    if let Some(w) = handle.get_webview_window("main") {
        let _ = w.minimize();
    }
    std::thread::sleep(std::time::Duration::from_millis(250));
    app.engine.send(Command::Action(action));
}

/// Like run_action, for things that don't need another window in front.
#[tauri::command]
fn run_action_quiet(app: State<App>, action: String) {
    app.engine.send(Command::Action(action));
}

#[tauri::command]
fn save_layout(app: State<App>, name: String) {
    app.engine.send(Command::SaveLayout(name));
}

#[derive(serde::Serialize)]
struct OpenApp {
    exe: String,
    title: String,
}

#[tauri::command]
fn open_apps() -> Vec<OpenApp> {
    let procs = win::processes();
    let me = std::process::id();
    let mut out: Vec<OpenApp> = vec![];
    for h in win::app_windows() {
        let pid = win::pid(h);
        let Some(exe) = procs.get(&pid) else { continue };
        if pid != me && !out.iter().any(|a| &a.exe == exe) {
            out.push(OpenApp { exe: exe.clone(), title: win::title(h) });
        }
    }
    out
}

#[tauri::command]
fn get_autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("Freeframe"), RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

#[tauri::command]
fn set_autostart(on: bool) -> Result<(), String> {
    let result = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let value: Vec<u16> = format!("\"{}\" --hidden", exe.display()).encode_utf16().chain([0]).collect();
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("Freeframe"), REG_SZ.0, Some(value.as_ptr() as *const _), (value.len() * 2) as u32)
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("Freeframe")) }
    };
    result.ok().map_err(|e| e.to_string())
}

static PALETTE_PENDING: AtomicBool = AtomicBool::new(false);

/// The settings window only exists while it is open, so it costs nothing otherwise.
fn show(handle: &AppHandle) {
    let handle = handle.clone();
    // windows must not be built from inside an event handler
    std::thread::spawn(move || {
        let window = handle.get_webview_window("main").or_else(|| {
            let cfg = handle.config().app.windows.first()?.clone();
            tauri::WebviewWindowBuilder::from_config(&handle, &cfg).ok()?.build().ok()
        });
        if let Some(w) = window {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
    });
}

#[tauri::command]
fn take_palette() -> bool {
    PALETTE_PENDING.swap(false, Ordering::Relaxed)
}

/// The only web pages Freeframe will open for the user.
const SITES: &[(&str, &str, &str)] = &[
    ("moewalls", "MoeWalls: animated wallpapers", "https://moewalls.com/"),
    ("motionbgs", "MotionBGs: video wallpapers", "https://motionbgs.com/"),
    ("pexels", "Pexels: free videos", "https://www.pexels.com/search/videos/wallpaper/"),
    ("pixabay", "Pixabay: free videos", "https://pixabay.com/videos/search/background/"),
    ("coverr", "Coverr: free loops", "https://coverr.co/"),
    ("wallhaven", "Wallhaven: pictures", "https://wallhaven.cc/"),
    ("unsplash", "Unsplash: photos", "https://unsplash.com/wallpapers"),
    ("shadertoy", "Shadertoy: shaders", "https://www.shadertoy.com/"),
];

#[tauri::command]
fn free_sites() -> Vec<(&'static str, &'static str)> {
    SITES.iter().map(|s| (s.0, s.1)).collect()
}

#[tauri::command]
fn open_site(handle: AppHandle, name: String) -> Result<(), String> {
    let url = match name.as_str() {
        "steamkey" => "https://steamcommunity.com/dev/apikey",
        other => SITES
            .iter()
            .map(|s| (s.0, s.2))
            .find(|s| s.0 == other)
            .map(|s| s.1)
            .ok_or("unknown site")?,
    };
    // the full-screen switcher would cover the browser
    close_picker(handle);
    keys::open(url);
    Ok(())
}

#[tauri::command]
fn open_workshop_page(handle: AppHandle, id: String) -> Result<(), String> {
    let id: u64 = id.parse().map_err(|_| "not a Workshop item")?;
    close_picker(handle);
    keys::open(&format!("steam://url/CommunityFilePage/{id}"));
    Ok(())
}

#[tauri::command]
async fn workshop_subscribe(id: String, on: bool) -> Result<(), String> {
    steam::set_subscribed(id.parse().map_err(|_| "not a Workshop item")?, on)
}

#[tauri::command]
async fn workshop_search(query: String, sort: String, page: u32, tag: String) -> Result<Vec<library::Item>, String> {
    steam::search(&query, &sort, page, &tag)
}

#[tauri::command]
fn has_steam_key() -> bool {
    steam::has_key()
}

#[tauri::command]
async fn save_steam_key(key: String) -> Result<(), String> {
    steam::save_key(&key)
}

#[tauri::command]
fn forget_steam_key() {
    steam::forget_key();
}

#[tauri::command]
async fn add_files(handle: AppHandle) -> Option<Vec<library::Item>> {
    let picked = handle.dialog().file()
        .add_filter("Pictures and videos", &["png", "jpg", "jpeg", "gif", "webp", "bmp", "mp4", "webm", "mkv", "mov"])
        .blocking_pick_files()?;
    let paths: Vec<_> = picked.into_iter().filter_map(|p| p.into_path().ok()).collect();
    library::add(&paths);
    Some(library(handle).await)
}

fn quit(handle: &AppHandle) {
    stop(handle);
    handle.exit(0);
}

/// Removes the wallpaper and undoes changes to windows and the taskbar.
fn stop(handle: &AppHandle) {
    let app = handle.state::<App>();
    if let Some(wall) = app.wall.get() {
        wall.stop();
    }
    bar::unreserve();
    accent::restore();
    inject::shutdown();
    app.engine.shutdown();
}

pub fn run() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|h, _, _| show(h)))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // after moving from a build folder or an update, start this copy with Windows
            if installed() && get_autostart() {
                let _ = set_autostart(true);
            }
            let cfg = Arc::new(Mutex::new(config::load()));
            let handle = app.handle().clone();
            let shared = cfg.clone();
            let engine = Engine::start(cfg.lock().unwrap().clone(), move |event| match event {
                Event::ShowPalette => {
                    PALETTE_PENDING.store(handle.get_webview_window("main").is_none(), Ordering::Relaxed);
                    show(&handle);
                    let _ = handle.emit("palette", ());
                }
                Event::ToggleAutoTile => change(&handle, |c| c.tiling.auto = !c.tiling.auto),
                Event::ToggleWallpaper => change(&handle, |c| {
                    if c.wallpaper.handed_off {
                        c.wallpaper.handed_off = false;
                    } else {
                        c.wallpaper.enabled = !c.wallpaper.enabled;
                    }
                }),
                Event::NextWallpaper => next_wallpaper(&handle),
                Event::OpenPicker => open_picker_window(&handle),
                Event::TogglePanel => overlay::toggle(&handle, "panel"),
                Event::ToggleDashboard => overlay::toggle(&handle, "dash"),
                Event::ToggleLyrics => change(&handle, |c| {
                    // lyrics live in the top bar, so switching them on shows it
                    c.top_bar.lyrics = !(c.top_bar.on && c.top_bar.lyrics);
                    c.top_bar.on |= c.top_bar.lyrics;
                }),
                Event::ToggleScroll => change(&handle, |c| {
                    let on = !(c.tiling.auto && c.tiling.kind == "scroll");
                    c.tiling.auto = on;
                    if on {
                        c.tiling.kind = "scroll".into();
                    }
                }),
                Event::Did(what) => {
                    let _ = handle.emit("did", what);
                }
                Event::LooksOff => {
                    let mut c = shared.lock().unwrap();
                    c.looks_enabled = false;
                    let _ = config::save(&c);
                    let _ = handle.emit("config", c.clone());
                }
                Event::LayoutSaved(layout) => {
                    let mut c = shared.lock().unwrap();
                    engine::store_layout(&mut c, *layout);
                    let updated = c.clone();
                    drop(c);
                    if let Some(state) = handle.try_state::<App>() {
                        state.engine.send(Command::Config(Box::new(updated.clone())));
                    }
                    let _ = handle.emit("config", updated);
                }
            });
            let status = engine.status.clone();
            allow_wallpaper_file(app.handle(), &cfg.lock().unwrap());
            switcher::init(app.handle().clone(), cfg.clone());
            inject::start(cfg.clone());
            app.manage(App { cfg: cfg.clone(), engine, wall: Default::default() });
            let wall = wallpaper::start(app.handle().clone(), cfg, status);
            let _ = app.state::<App>().wall.set(wall);

            let open = MenuItem::with_id(app, "open", "Open Freeframe", true, None::<&str>)?;
            let walls = MenuItem::with_id(app, "walls", "Wallpapers", true, None::<&str>)?;
            let pause = MenuItem::with_id(app, "pause", "Pause / resume", true, None::<&str>)?;
            let restore = MenuItem::with_id(app, "restore", "Restore all windows", true, None::<&str>)?;
            let exit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &walls, &pause, &restore, &exit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().expect("icon is embedded").clone())
                .tooltip("Freeframe")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|h, e| {
                    let state = h.state::<App>();
                    match e.id.as_ref() {
                        "open" => show(h),
                        "walls" => open_picker_window(h),
                        "pause" => {
                            let paused = state.engine.status.lock().unwrap().paused;
                            state.engine.send(Command::SetPaused(!paused));
                        }
                        "restore" => {
                            restore_all(state);
                        }
                        "quit" => {
                            let h = h.clone();
                            // off the main thread: closing the wallpaper needs the event loop
                            std::thread::spawn(move || quit(&h));
                        }
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        show(tray.app_handle());
                    }
                })
                .build(app)?;

            if !std::env::args().any(|a| a == "--hidden") {
                show(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config, set_config, default_config, status, set_paused, restore_all, run_action, save_layout, open_apps,
            get_autostart, set_autostart, run_action_quiet, get_wallpaper, pick_file, export_settings, import_settings,
            open_picker, close_picker, overlay::close_overlay, overlay::panel_state, overlay::set_volume, overlay::power, overlay::open_settings, overlay::lyrics, library, pick_folder, wallhaven_search, apply_wallpaper, set_favourites,
            take_palette, free_sites, open_site, open_workshop_page, workshop_subscribe, workshop_search, has_steam_key,
            save_steam_key, forget_steam_key, add_files,
            wallpaper_for, screens, taskbar_switches, set_taskbar_switch, get_cards, set_events,
            now_playing, find_city, weather, check_update, open_release, app_info, install_update,
            bar_state, bar_size, theme, window_glass, on_battery, deep_problem, try_sound, switcher_view, switcher_pick, switcher_key, export_theme, import_theme
        ])
        .build(tauri::generate_context!())
        .expect("Freeframe failed to start")
        .run(|_, event| {
            // closing the last window leaves Freeframe running in the tray
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
                api.prevent_exit();
            }
        });
}
