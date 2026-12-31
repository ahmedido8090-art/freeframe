//! The background thread that owns hotkeys, the mouse hook and all window changes.

use crate::config::{self, Config, Layout, SavedWindow};
use windows::Win32::Graphics::Gdi::HMONITOR;
use crate::geometry::{self, Rect};
use crate::looks::{colorref, Looks};
use crate::ribbon::{self, Ribbon};
use crate::{desktop, glass, guard, keys, pip, sound, switcher, taskbar, win};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_COMMAND_QUEUED: u32 = WM_APP + 1;
const WM_DRAG_MOVE: u32 = WM_APP + 2;
const WM_DRAG_END: u32 = WM_APP + 3;
const WM_WHEEL: u32 = WM_APP + 4;
const WM_MASK: u32 = WM_APP + 5;

const WM_DOUBLE: u32 = WM_APP + 6;

pub enum Command {
    Config(Box<Config>),
    Action(String),
    RestoreAll,
    SetPaused(bool),
    SaveLayout(String),
    Quit(Sender<()>),
}

#[derive(serde::Serialize, Clone, Default)]
pub struct Status {
    pub paused: bool,
    pub reason: String,
    /// paused because of a game, so heavy things should be unloaded
    pub game: bool,
    pub hotkey_errors: Vec<String>,
}

/// Events the engine sends back to the app.
pub enum Event {
    ShowPalette,
    LayoutSaved(Box<Layout>),
    LooksOff,
    ToggleAutoTile,
    ToggleWallpaper,
    NextWallpaper,
    OpenPicker,
    ToggleScroll,
    TogglePanel,
    ToggleDashboard,
    /// a gesture was used, so the walkthrough can tick it off
    Did(String),
}

pub struct Engine {
    tx: Sender<Command>,
    thread: u32,
    pub status: Arc<Mutex<Status>>,
}

impl Engine {
    pub fn send(&self, c: Command) {
        if self.tx.send(c).is_ok() {
            unsafe {
                let _ = PostThreadMessageW(self.thread, WM_COMMAND_QUEUED, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Restores every window, then stops the thread.
    pub fn shutdown(&self) {
        let (done, wait) = channel();
        self.send(Command::Quit(done));
        let _ = wait.recv_timeout(Duration::from_secs(3));
    }

    pub fn start(cfg: Config, on_event: impl Fn(Event) + Send + 'static) -> Engine {
        let (tx, rx) = channel();
        let (ready, thread) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let shared = status.clone();
        watch_engine();
        std::thread::spawn(move || {
            unsafe {
                // create the message queue before anyone posts to it
                let mut m = MSG::default();
                let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
                let _ = ready.send(GetCurrentThreadId());
            }
            State::new(cfg, rx, shared, Box::new(on_event)).run();
        });
        Engine { tx, thread: thread.recv().unwrap_or(0), status }
    }
}

// ---------------------------------------------------------------- trouble record

/// The engine's latest steps, written out only if it crashes or stops responding.
static STEPS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static BEAT: AtomicU32 = AtomicU32::new(0);

fn step(what: impl Into<String>) {
    let what = what.into();
    if let Ok(mut s) = STEPS.lock() {
        if s.back() != Some(&what) {
            s.push_back(what);
            if s.len() > 12 {
                s.pop_front();
            }
        }
    }
}

fn steps() -> String {
    STEPS.lock().map(|s| s.iter().cloned().collect::<Vec<_>>().join(" > ")).unwrap_or_default()
}

/// Watches from outside, because a stuck or crashed engine cannot report itself.
fn watch_engine() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        note_hook(&format!("crash: {info}; steps: {}", steps()));
        before(info);
    }));
    std::thread::spawn(|| {
        let (mut last, mut still) = (0, 0u32);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let beat = BEAT.load(Ordering::Relaxed);
            still = if beat == last { still + 1 } else { 0 };
            last = beat;
            if still == 4 {
                note_hook(&format!("engine not responding; steps: {}", steps()));
            }
        }
    });
}

// ---------------------------------------------------------------- mouse hook

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Move,
    Resize { left: bool, top: bool },
    /// button: 3 middle, 4 and 5 the side buttons
    Press { button: u8 },
}

#[derive(Clone, Copy)]
struct Drag {
    window: isize,
    kind: Kind,
    start: (i32, i32),
    rect: Rect,
    now: (i32, i32),
}

#[derive(Default)]
struct HookState {
    modifier: String,
    drag_on: bool,
    resize_on: bool,
    wheel_on: bool,
    /// modifier + Shift + wheel moves along the scrolling columns
    scroll_on: bool,
    double_on: bool,
    /// which of buttons 3, 4, 5 do anything
    buttons: [bool; 3],
    ignored: Vec<isize>,
    drag: Option<Drag>,
    move_posted: bool,
    last_down: Option<(u32, i32, i32)>,
    swallow_up: bool,
}

static HOOK: Mutex<Option<HookState>> = Mutex::new(None);
/// Set by the engine so the hook does nothing while paused, even before unhooking.
static HOOK_ACTIVE: AtomicBool = AtomicBool::new(false);
/// Counts callbacks, so the engine can tell when Windows has stopped calling us.
static HOOK_CALLS: AtomicU32 = AtomicU32::new(0);
/// The longest recent callback in milliseconds, if one was slow enough to matter.
static HOOK_SLOW: AtomicU32 = AtomicU32::new(0);
/// A callback slower than this is worth noting; Windows drops hooks that stall.
const SLOW_MS: u32 = 100;

fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}

fn modifier_down(m: &str) -> bool {
    match m {
        "win" => down(VK_LWIN) || down(VK_RWIN),
        "ctrl+alt" => down(VK_CONTROL) && down(VK_MENU),
        _ => down(VK_MENU) && !down(VK_CONTROL),
    }
}

/// Stops Windows from opening the Start menu or an app menu when the modifier is released.
pub(crate) fn mask_modifier() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: flags, ..Default::default() } },
    };
    unsafe {
        SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
    }
}

fn post(msg: u32, w: usize, l: isize) {
    unsafe {
        let _ = PostThreadMessageW(ENGINE_THREAD.load(Ordering::Relaxed), msg, WPARAM(w), LPARAM(l));
    }
}

static ENGINE_THREAD: AtomicU32 = AtomicU32::new(0);

/// The mouse hook has a thread to itself: Windows holds every mouse event until
/// the hook answers, so it must never wait behind styling or process scans.
struct MouseHook {
    thread: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

impl MouseHook {
    fn start() -> Option<MouseHook> {
        let (ready, installed) = channel();
        let join = std::thread::spawn(move || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // creates the queue
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let hook = GetModuleHandleW(None)
                .ok()
                .and_then(|i| SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(i.into()), 0).ok());
            let _ = ready.send(hook.is_some().then(|| GetCurrentThreadId()));
            let Some(hook) = hook else { return };
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
            let _ = UnhookWindowsHookEx(hook);
        });
        let thread = installed.recv().ok().flatten()?;
        Some(MouseHook { thread, join: Some(join) })
    }
}

impl Drop for MouseHook {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Keeps the callback tiny: record the gesture and let the message loop do the work.
unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        HOOK_CALLS.fetch_add(1, Ordering::Relaxed);
        if HOOK_ACTIVE.load(Ordering::Relaxed) {
            let data = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
            let began = Instant::now();
            let ours = handle_mouse(wp.0 as u32, data);
            let ms = began.elapsed().as_millis() as u32;
            if ms >= SLOW_MS {
                HOOK_SLOW.fetch_max(ms, Ordering::Relaxed);
            }
            if ours {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// 3 = middle, 4 and 5 = side buttons
fn button_of(msg: u32, d: &MSLLHOOKSTRUCT) -> Option<u8> {
    match msg {
        WM_MBUTTONDOWN | WM_MBUTTONUP => Some(3),
        WM_XBUTTONDOWN | WM_XBUTTONUP => Some(if d.mouseData >> 16 == 1 { 4 } else { 5 }),
        _ => None,
    }
}

fn handle_mouse(msg: u32, d: &MSLLHOOKSTRUCT) -> bool {
    let Ok(mut guard) = HOOK.lock() else { return false };
    let Some(s) = guard.as_mut() else { return false };
    let (x, y) = (d.pt.x, d.pt.y);

    if s.swallow_up && msg == WM_LBUTTONUP {
        s.swallow_up = false;
        return true;
    }
    if let Some(drag) = s.drag.as_mut() {
        let released = match drag.kind {
            Kind::Move => msg == WM_LBUTTONUP,
            Kind::Resize { .. } => msg == WM_RBUTTONUP,
            Kind::Press { button } => {
                matches!(msg, WM_MBUTTONUP | WM_XBUTTONUP) && button_of(msg, d) == Some(button)
            }
        };
        if msg == WM_MOUSEMOVE {
            drag.now = (x, y);
            if !s.move_posted {
                s.move_posted = true;
                post(WM_DRAG_MOVE, 0, 0);
            }
            return false; // let the cursor move
        }
        if released {
            drag.now = (x, y);
            post(WM_DRAG_END, 0, 0);
            return true;
        }
        if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
            post(WM_DRAG_END, 0, 0); // a release got lost
        }
        return false;
    }

    let button = button_of(msg, d);
    let wanted = match msg {
        WM_LBUTTONDOWN => s.drag_on || s.double_on,
        WM_RBUTTONDOWN => s.resize_on,
        WM_MBUTTONDOWN | WM_XBUTTONDOWN => button.is_some_and(|b| s.buttons[b as usize - 3]),
        WM_MOUSEWHEEL => s.wheel_on || (s.scroll_on && down(VK_SHIFT)),
        _ => false,
    };
    if !wanted || !modifier_down(&s.modifier) {
        return false;
    }
    let h = win::root_at(x, y);
    if !win::is_app_window(h) || s.ignored.contains(&win::id(h)) {
        return false;
    }
    // injecting a key from inside the hook can stall it, so the engine does that
    post(WM_MASK, 0, 0);
    if msg == WM_MOUSEWHEEL {
        let delta = (d.mouseData >> 16) as i16;
        post(WM_WHEEL, win::id(h) as usize, delta as isize);
        return true;
    }
    if msg == WM_LBUTTONDOWN && s.double_on {
        let limit = unsafe { GetDoubleClickTime() };
        let double = s.last_down.is_some_and(|(t, lx, ly)| {
            d.time.wrapping_sub(t) <= limit && (x - lx).abs() < 8 && (y - ly).abs() < 8
        });
        s.last_down = (!double).then_some((d.time, x, y));
        if double {
            s.swallow_up = true;
            post(WM_DOUBLE, win::id(h) as usize, 0);
            return true;
        }
        if !s.drag_on {
            s.swallow_up = true;
            return true;
        }
    }
    let r = win::window_rect(h);
    let kind = match (msg, button) {
        (_, Some(button)) => Kind::Press { button },
        (WM_LBUTTONDOWN, _) => Kind::Move,
        _ => Kind::Resize { left: x < r.x + r.w / 2, top: y < r.y + r.h / 2 },
    };
    s.drag = Some(Drag { window: win::id(h), kind, start: (x, y), rect: r, now: (x, y) });
    true
}

thread_local! {
    static EVENTS: RefCell<Vec<(u32, isize)>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn win_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == 0 && !h.0.is_null() {
        EVENTS.with(|e| e.borrow_mut().push((event, win::id(h))));
    }
}

// ---------------------------------------------------------------- engine state

struct Animation {
    from: Rect,
    to: Rect,
    start: Instant,
    ms: u32,
}

/// A window we made see-through for a moment to animate it in or out.
struct Fade {
    start: Instant,
    ms: u32,
    to: u8,
    closing: bool,
    asked: bool,
}

struct Glide {
    window: isize,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    last: Instant,
}

struct State {
    cfg: Config,
    rx: Receiver<Command>,
    status: Arc<Mutex<Status>>,
    emit: Box<dyn Fn(Event)>,
    looks: Looks,
    procs: HashMap<u32, String>,
    procs_at: Instant,
    hook: Option<MouseHook>,
    /// cursor position and callback count at the last health check
    hook_seen: ((i32, i32), u32),
    /// health checks in a row where the mouse moved and the hook heard nothing
    hook_missed: u8,
    hook_checked: Instant,
    /// the held button's swipe already acted, so releasing it does nothing more
    swiped: bool,
    /// set while a gesture's action runs, to skip every animation
    instant: bool,
    /// windows whose transitions are off for a moment
    still: Vec<(isize, Instant)>,
    hotkeys: Vec<String>,
    manual_pause: bool,
    game_pause: Option<String>,
    looks_at: Instant,
    guard_at: Instant,
    anims: HashMap<isize, Animation>,
    glide: Option<Glide>,
    trail: VecDeque<(Instant, i32, i32)>,
    move_start: Option<(isize, Rect)>,
    corner: Option<(usize, Instant, bool)>,
    hue: f32,
    wheel_opacity: HashMap<isize, u8>,
    /// pid -> lives in a game folder, so each process is only queried once
    game_pids: RefCell<HashMap<u32, bool>>,
    /// auto tiling: window order, and what was last arranged
    tile_order: Vec<isize>,
    tiled: Vec<(isize, isize)>,
    tile_at: Instant,
    ribbon: Ribbon,
    /// shake detection: last x, direction, reversal times
    shake: (i32, i32, VecDeque<Instant>, bool),
    /// windows already seen, so only new ones get an opening animation
    known: std::collections::HashSet<isize>,
    fades: HashMap<isize, Fade>,
    bar_at: Instant,
    quit: Option<Sender<()>>,
}

fn hsv_colorref(h: f32) -> u32 {
    let x = (255.0 * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs())) as u32;
    let (r, g, b) = match h as u32 / 60 {
        0 => (255, x, 0),
        1 => (x, 255, 0),
        2 => (0, 255, x),
        3 => (0, x, 255),
        4 => (x, 0, 255),
        _ => (255, 0, x),
    };
    r | (g << 8) | (b << 16)
}

fn parse_keys(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut key = None;
    for part in s.to_lowercase().split('+').map(str::trim) {
        match part {
            "ctrl" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" => mods |= MOD_WIN,
            "left" => key = Some(VK_LEFT.0 as u32),
            "right" => key = Some(VK_RIGHT.0 as u32),
            "up" => key = Some(VK_UP.0 as u32),
            "down" => key = Some(VK_DOWN.0 as u32),
            "space" => key = Some(VK_SPACE.0 as u32),
            "enter" => key = Some(VK_RETURN.0 as u32),
            "tab" => key = Some(VK_TAB.0 as u32),
            "pageup" => key = Some(VK_PRIOR.0 as u32),
            "pagedown" => key = Some(VK_NEXT.0 as u32),
            "home" => key = Some(VK_HOME.0 as u32),
            "end" => key = Some(VK_END.0 as u32),
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
                key = Some(k.as_bytes()[0].to_ascii_uppercase() as u32)
            }
            k => {
                let n: u32 = k.strip_prefix('f')?.parse().ok()?;
                if !(1..=24).contains(&n) {
                    return None;
                }
                key = Some(VK_F1.0 as u32 + n - 1)
            }
        }
    }
    // a bare key would swallow normal typing
    (mods != MOD_NOREPEAT).then_some(())?;
    Some((mods, key?))
}

impl State {
    fn new(cfg: Config, rx: Receiver<Command>, status: Arc<Mutex<Status>>, emit: Box<dyn Fn(Event)>) -> State {
        let now = Instant::now();
        State {
            cfg,
            rx,
            status,
            emit,
            looks: Looks::default(),
            procs: HashMap::new(),
            procs_at: now,
            hook: None,
            hook_seen: ((0, 0), 0),
            hook_missed: 0,
            hook_checked: now,
            swiped: false,
            instant: false,
            still: vec![],
            hotkeys: vec![],
            manual_pause: false,
            game_pause: None,
            looks_at: now,
            guard_at: now,
            anims: HashMap::new(),
            glide: None,
            trail: VecDeque::new(),
            move_start: None,
            corner: None,
            hue: 0.0,
            wheel_opacity: HashMap::new(),
            game_pids: RefCell::default(),
            tile_order: vec![],
            tiled: vec![],
            tile_at: now,
            ribbon: Ribbon::default(),
            shake: (0, 0, VecDeque::new(), false),
            known: win::app_windows().into_iter().map(win::id).collect(),
            fades: HashMap::new(),
            bar_at: now,
            quit: None,
        }
    }

    fn paused(&self) -> bool {
        self.manual_pause || self.game_pause.is_some()
    }

    fn run(mut self) {
        ENGINE_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
        Looks::recover();
        ribbon::recover();
        self.procs = win::processes();
        self.game_pause = self.pause_reason();
        desktop::show_icons(!self.cfg.hide_icons);
        taskbar::restore();
        taskbar::apply(&self.cfg.taskbar, self.glass());
        self.sync_input();
        unsafe {
            // out-of-context event hooks run in our process; nothing is injected
            for (a, b) in [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
                (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
            ] {
                SetWinEventHook(a, b, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            }
        }
        let mut msg = MSG::default();
        while self.quit.is_none() {
            BEAT.fetch_add(1, Ordering::Relaxed);
            let busy = !self.anims.is_empty() || self.glide.is_some() || !self.fades.is_empty()
                || (self.move_start.is_some() && down(VK_LBUTTON));
            let tick = match self.cfg.performance.as_str() {
                _ if busy => 8,
                "eco" => 500,
                "smooth" => 33,
                _ => 100,
            };
            unsafe {
                MsgWaitForMultipleObjects(None, false, tick, QS_ALLINPUT);
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    self.message(&msg);
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            for (event, id) in EVENTS.with(|e| e.take()) {
                self.window_event(event, id);
            }
            self.tick();
        }
        self.release_input();
        switcher::keyboard(false);
        self.finish_fades();
        self.release_still(true);
        self.ribbon.unpark_all();
        self.looks.restore_all();
        desktop::show_icons(true);
        taskbar::restore();
        if let Some(done) = self.quit.take() {
            let _ = done.send(());
        }
    }

    fn message(&mut self, m: &MSG) {
        if m.message >= WM_APP || m.message == WM_HOTKEY {
            step(format!("message {}", m.message));
        }
        match m.message {
            WM_COMMAND_QUEUED => {
                while let Ok(c) = self.rx.try_recv() {
                    self.command(c);
                }
            }
            WM_HOTKEY => {
                if let Some(a) = self.hotkeys.get(m.wParam.0).cloned() {
                    self.action(&a);
                }
            }
            WM_DRAG_MOVE => self.drag_move(),
            WM_DRAG_END => self.drag_end(),
            WM_MASK => mask_modifier(),
            WM_WHEEL => {
                (self.emit)(Event::Did("wheel".into()));
                self.wheel(m.wParam.0 as isize, m.lParam.0)
            }
            WM_DOUBLE => {
                let a = self.cfg.gestures.double_click.clone();
                self.gesture(&a, m.wParam.0 as isize);
            }
            _ => {}
        }
    }

    fn command(&mut self, c: Command) {
        match c {
            Command::Config(cfg) => {
                if self.cfg.looks_enabled && !cfg.looks_enabled {
                    self.looks.restore_all();
                }
                self.cfg = *cfg;
                self.wheel_opacity.clear();
                self.tiled.clear();
                if !self.scrolling() {
                    self.ribbon.unpark_all();
                }
                taskbar::apply(&self.cfg.taskbar, self.glass());
                desktop::show_icons(!self.cfg.hide_icons);
                self.release_input();
                self.sync_input();
                self.apply_looks();
            }
            Command::Action(a) => self.action(&a),
            Command::RestoreAll => {
                self.wheel_opacity.clear();
                self.cfg.looks_enabled = false;
                self.looks.restore_all();
                (self.emit)(Event::LooksOff);
            }
            Command::SetPaused(p) => {
                self.manual_pause = p;
                if p {
                    self.anims.clear();
                    self.ribbon.unpark_all();
                }
                self.tiled.clear();
                self.sync_input();
            }
            Command::SaveLayout(name) => {
                let windows = self
                    .targets()
                    .into_iter()
                    .filter(|&id| !win::minimized(win::hwnd(id)))
                    .map(|id| {
                        let h = win::hwnd(id);
                        let r = win::visible_rect(h);
                        SavedWindow { exe: self.exe(id), class: win::class_name(h), rect: [r.x, r.y, r.w, r.h] }
                    })
                    .collect();
                (self.emit)(Event::LayoutSaved(Box::new(Layout { name, windows })));
            }
            Command::Quit(done) => self.quit = Some(done),
        }
    }

    // ---- input registration

    fn release_input(&mut self) {
        HOOK_ACTIVE.store(false, Ordering::Relaxed);
        self.hook = None;
        self.swiped = false;
        for i in 0..self.hotkeys.len() {
            unsafe {
                let _ = UnregisterHotKey(None, i as i32);
            }
        }
        self.hotkeys.clear();
        *HOOK.lock().unwrap() = None;
    }

    /// Makes hooks and hotkeys match the config and pause state. While paused
    /// they are fully removed, not merely ignored.
    fn sync_input(&mut self) {
        self.release_input();
        switcher::keyboard(self.cfg.switcher && !self.paused());
        let mut errors = vec![];
        if !self.paused() {
            for h in self.cfg.hotkeys.clone() {
                if h.keys.trim().is_empty() {
                    continue;
                }
                let ok = parse_keys(&h.keys).is_some_and(|(mods, vk)| unsafe {
                    RegisterHotKey(None, self.hotkeys.len() as i32, mods, vk).is_ok()
                });
                if ok {
                    self.hotkeys.push(h.action);
                } else {
                    errors.push(h.keys);
                }
            }
            let m = &self.cfg.movement;
            if m.enabled {
                let g = &self.cfg.gestures;
                let swipes = [&g.swipe_up, &g.swipe_down, &g.swipe_left, &g.swipe_right].iter().any(|a| !a.is_empty());
                let clicks = [&m.middle_click, &g.side1, &g.side2];
                let swipe_on = ["middle", "side1", "side2"].map(|n| swipes && g.swipe_button == n);
                *HOOK.lock().unwrap() = Some(HookState {
                    modifier: m.modifier.clone(),
                    drag_on: m.drag,
                    resize_on: m.resize,
                    wheel_on: !g.wheel.is_empty(),
                    scroll_on: self.cfg.tiling.auto && self.cfg.tiling.kind == "scroll",
                    double_on: !g.double_click.is_empty(),
                    buttons: std::array::from_fn(|i| swipe_on[i] || !clicks[i].is_empty()),
                    ignored: self.ignored(),
                    ..Default::default()
                });
                self.hook = MouseHook::start();
                HOOK_ACTIVE.store(self.hook.is_some(), Ordering::Relaxed);
            }
        }
        let reason = self.game_pause.clone().unwrap_or_else(|| {
            if self.manual_pause { "paused by you".into() } else { String::new() }
        });
        let mut s = self.status.lock().unwrap();
        s.paused = self.paused();
        s.game = self.game_pause.as_deref().is_some_and(|r| r != "fullscreen app in front");
        s.reason = reason;
        if !self.paused() {
            s.hotkey_errors = errors;
        }
    }

    /// Windows silently removes a mouse hook that answers too slowly, and says
    /// nothing. If the cursor keeps moving and we hear none of it, hook again.
    fn check_hook(&mut self, now: Instant) {
        if self.hook.is_none() || now - self.hook_checked < Duration::from_millis(1000) {
            return;
        }
        self.hook_checked = now;
        let slow = HOOK_SLOW.swap(0, Ordering::Relaxed);
        if slow > 0 {
            note_hook(&format!("mouse hook took {slow} ms to answer"));
        }
        let seen = (win::cursor(), HOOK_CALLS.load(Ordering::Relaxed));
        let deaf = seen.0 != self.hook_seen.0 && seen.1 == self.hook_seen.1;
        self.hook_seen = seen;
        self.hook_missed = if deaf { self.hook_missed + 1 } else { 0 };
        if self.hook_missed < 2 {
            return;
        }
        self.hook_missed = 0;
        self.hook = None;
        // a button release may have gone unheard along with everything else
        if let Some(s) = HOOK.lock().unwrap().as_mut() {
            s.drag = None;
            s.move_posted = false;
            s.swallow_up = false;
        }
        self.swiped = false;
        self.hook = MouseHook::start();
        HOOK_ACTIVE.store(self.hook.is_some(), Ordering::Relaxed);
        note_hook("mouse hook stopped hearing the mouse; installed it again");
    }

    // ---- window bookkeeping

    fn exe(&self, id: isize) -> String {
        self.procs.get(&win::pid(win::hwnd(id))).cloned().unwrap_or_default()
    }

    fn is_ignored(&self, id: isize) -> bool {
        let exe = self.exe(id);
        guard::is_game_name(&exe, &self.cfg.guard.games)
            || self.in_game_folder(win::pid(win::hwnd(id)))
            || self.cfg.rules.iter().any(|r| r.ignore && r.exe.eq_ignore_ascii_case(&exe))
    }

    fn in_game_folder(&self, pid: u32) -> bool {
        *self
            .game_pids
            .borrow_mut()
            .entry(pid)
            .or_insert_with(|| win::process_path(pid).is_some_and(|p| guard::is_game_path(&p)))
    }

    fn pause_reason(&self) -> Option<String> {
        let fg = win::foreground();
        guard::pause_reason(&self.cfg.guard, &self.procs).or_else(|| {
            (!fg.0.is_null() && self.in_game_folder(win::pid(fg)))
                .then(|| format!("game in front: {}", self.exe(win::id(fg))))
        })
    }

    fn ignored(&self) -> Vec<isize> {
        win::app_windows().into_iter().map(win::id).filter(|&i| self.is_ignored(i)).collect()
    }

    /// App windows we are allowed to touch, front first.
    fn targets(&self) -> Vec<isize> {
        let me = std::process::id();
        win::app_windows()
            .into_iter()
            .filter(|&h| win::pid(h) != me)
            .map(win::id)
            .filter(|&i| !self.is_ignored(i))
            .collect()
    }

    /// Whether glass is on, and if so whether it is dark.
    fn glass(&self) -> Option<bool> {
        (glass::style(&self.cfg) == "glass").then(|| glass::dark(&self.cfg))
    }

    fn apply_looks(&mut self) {
        if self.paused() {
            return;
        }
        let fg = win::id(win::foreground());
        let on = self.cfg.looks_enabled;
        let rainbow = (on && self.cfg.rainbow).then(|| hsv_colorref(self.hue));
        let see_through = (on && self.glass().is_some() && self.cfg.glass_solid < 100)
            .then(|| (self.cfg.glass_solid.max(70) as u32 * 255 / 100) as u8);
        for id in self.targets() {
            if self.fades.contains_key(&id) {
                continue;
            }
            let exe = self.exe(id);
            let mut look = if on { self.cfg.look.clone() } else { Default::default() };
            if let Some(r) = self.cfg.rules.iter().find(|r| on && r.exe.eq_ignore_ascii_case(&exe)) {
                look = look.merged(&r.look);
            }
            // glass: other apps let the desktop through a little, never a video
            // or anything else that fills the screen
            if look.opacity.is_none() && !win::is_fullscreen(win::hwnd(id)) {
                look.opacity = see_through;
                look.inactive_opacity = look.inactive_opacity.or(see_through);
            }
            if let Some(&a) = self.wheel_opacity.get(&id) {
                look.opacity = Some(a);
                look.inactive_opacity = Some(a);
            }
            if on && self.cfg.match_wallpaper {
                let c = &self.cfg.wallpaper.colors;
                look.border = c[0].clone();
                look.inactive_border = c[2].clone();
            }
            let pulse = (on && self.cfg.breathe && rainbow.is_none())
                .then(|| colorref(&look.border).or(colorref("#8b7bff")))
                .flatten()
                .map(|c| {
                    let k = 0.65 + 0.35 * (self.hue.to_radians() * 3.0).sin();
                    [0, 8, 16].iter().map(|s| ((((c >> s) & 255) as f32 * k) as u32) << s).sum::<u32>()
                });
            self.looks.apply(id, &look, id == fg, rainbow.or(pulse));
        }
        self.looks.flush();
    }

    fn window_event(&mut self, event: u32, id: isize) {
        step(format!("window event {event:#x} from {}", self.exe(id)));
        if self.paused() && event != EVENT_SYSTEM_FOREGROUND {
            return;
        }
        match event {
            EVENT_SYSTEM_FOREGROUND => {
                self.check_guard();
                self.apply_looks();
                // switching to a parked window scrolls to it
                if self.scrolling() && !self.paused() {
                    self.auto_tile(false);
                }
            }
            EVENT_OBJECT_SHOW => {
                if win::is_app_window(win::hwnd(id)) {
                    if !self.procs.contains_key(&win::pid(win::hwnd(id))) {
                        self.procs = win::processes();
                    }
                    if self.is_ignored(id) {
                        if let Some(s) = HOOK.lock().unwrap().as_mut() {
                            s.ignored.push(id);
                        }
                    } else if self.known.insert(id) && win::pid(win::hwnd(id)) != std::process::id() {
                        self.animate_open(id);
                    }
                }
            }
            EVENT_SYSTEM_MOVESIZESTART => {
                self.anims.remove(&id);
                self.move_start = Some((id, win::visible_rect(win::hwnd(id))));
            }
            EVENT_SYSTEM_MOVESIZEEND => {
                // magnet for ordinary title-bar drags; resizes are left alone
                let start = self.move_start.take().filter(|s| s.0 == id);
                let h = win::hwnd(id);
                let m = &self.cfg.movement;
                if let (Some((_, before)), true) = (start, self.cfg.tiling.auto) {
                    let now = win::visible_rect(h);
                    // a border drag is a resize, not a drop onto another window,
                    // even when it ends with the cursor over one
                    let resized = (before.w, before.h) != (now.w, now.h)
                        && !win::maximized(h)
                        && win::monitor_at(before.x + before.w / 2, before.y + before.h / 2) == win::monitor_of(h);
                    if resized {
                        if self.scrolling() {
                            self.keep_width(id);
                        }
                        self.auto_tile(true);
                    } else {
                        let (x, y) = win::cursor();
                        self.drop_tiled(id, x, y);
                    }
                    return;
                }
                if let Some((_, before)) = start {
                    let now = win::visible_rect(h);
                    if m.enabled && m.magnet && !self.is_ignored(id) && !win::maximized(h) && (before.w, before.h) == (now.w, now.h) {
                        let to = self.magnetized(id, now);
                        if to != now {
                            self.move_visible(id, to);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn check_guard(&mut self) {
        let reason = self.pause_reason();
        if reason != self.game_pause {
            // nothing of ours stays floating over a game
            if reason.as_deref().is_some_and(|r| r != "fullscreen app in front") {
                pip::close_all();
            }
            let was = self.paused();
            self.game_pause = reason;
            if was != self.paused() {
                self.glide = None;
                self.anims.clear();
                self.finish_fades();
                self.sync_input();
            } else {
                let mut s = self.status.lock().unwrap();
                s.game = self.game_pause.as_deref().is_some_and(|r| r != "fullscreen app in front");
                s.reason = self.game_pause.clone().unwrap_or_default();
            }
        }
    }

    // ---- periodic work

    fn tick(&mut self) {
        let now = Instant::now();
        let eco = self.cfg.performance == "eco";
        if now - self.procs_at > Duration::from_millis(if eco { 5000 } else { 2000 }) {
            self.procs_at = now;
            self.procs = win::processes();
            let procs = &self.procs;
            self.game_pids.get_mut().retain(|pid, _| procs.contains_key(pid));
        }
        if now - self.guard_at > Duration::from_millis(if eco { 1500 } else { 500 }) {
            self.guard_at = now;
            step("check for games");
            self.check_guard();
        }
        if now - self.bar_at >= Duration::from_millis(700) {
            self.bar_at = now;
            step("taskbar");
            taskbar::apply(&self.cfg.taskbar, self.glass());
        }
        self.fade();
        self.release_still(false);
        if self.paused() {
            return;
        }
        self.check_hook(now);
        self.animate();
        self.follow_border_drag();
        self.step_glide();
        self.hot_corners();
        if self.cfg.tiling.auto && now - self.tile_at >= Duration::from_millis(if eco { 900 } else { 350 }) {
            self.tile_at = now;
            step("tiling");
            self.auto_tile(false);
        }
        let every = match self.cfg.performance.as_str() {
            _ if (self.cfg.rainbow || self.cfg.breathe) && !eco => if self.cfg.performance == "smooth" { 33 } else { 100 },
            "eco" => 2000,
            _ => 500,
        };
        if now - self.looks_at >= Duration::from_millis(every) {
            let secs = (now - self.looks_at).as_secs_f32().min(0.5);
            self.looks_at = now;
            self.hue = (self.hue + secs * 15.0 * self.cfg.rainbow_speed as f32) % 360.0;
            step("window looks");
            self.apply_looks();
        }
    }

    fn animate(&mut self) {
        self.anims.retain(|&id, a| {
            let t = (a.start.elapsed().as_secs_f32() * 1000.0 / a.ms.max(1) as f32).min(1.0);
            let e = 1.0 - (1.0 - t).powi(3);
            let lerp = |p: i32, q: i32| p + ((q - p) as f32 * e).round() as i32;
            win::set_rect(
                win::hwnd(id),
                Rect::new(lerp(a.from.x, a.to.x), lerp(a.from.y, a.to.y), lerp(a.from.w, a.to.w), lerp(a.from.h, a.to.h)),
            );
            t < 1.0
        });
    }

    /// Takes over a window's transparency for a moment. Windows that manage
    /// their own are left alone.
    fn start_fade(&mut self, id: isize, ms: u32, closing: bool) -> bool {
        let h = win::hwnd(id);
        let ex = win::ex_style(h);
        if ex & WS_EX_LAYERED.0 != 0 && !closing {
            return false;
        }
        self.looks.restore(id);
        win::set_ex_style(h, win::ex_style(h) | WS_EX_LAYERED.0);
        let from = if closing { 255 } else { 25 };
        win::set_alpha(h, from);
        self.fades.insert(id, Fade { start: Instant::now(), ms: ms.clamp(80, 600), to: 255, closing, asked: false });
        true
    }

    fn animate_open(&mut self, id: isize) {
        let a = self.cfg.animations.clone();
        if a.open.is_empty() || self.cfg.performance == "eco" || win::maximized(win::hwnd(id)) {
            return;
        }
        if self.start_fade(id, a.duration_ms, false) && a.open != "fade" {
            let to = win::window_rect(win::hwnd(id));
            let shift = if a.open == "rise" { 40 } else { -40 };
            let from = Rect::new(to.x, to.y + shift, to.w, to.h);
            win::set_rect(win::hwnd(id), from);
            self.anims.insert(id, Animation { from, to, start: Instant::now(), ms: a.duration_ms.clamp(80, 600) });
        }
    }

    fn fade(&mut self) {
        let mut done = vec![];
        for (&id, f) in self.fades.iter_mut() {
            let h = win::hwnd(id);
            let elapsed = f.start.elapsed().as_millis() as u32;
            let t = (elapsed as f32 / f.ms as f32).min(1.0);
            if f.closing {
                win::set_alpha(h, (255.0 - 215.0 * t) as u8);
                if t >= 1.0 && !f.asked {
                    f.asked = true;
                    win::close(h);
                }
                // still there a moment later: it is asking to save, so show it again
                if !unsafe { IsWindow(Some(h)) }.as_bool() || elapsed > f.ms + 350 {
                    done.push(id);
                }
            } else {
                win::set_alpha(h, (25.0 + (f.to as f32 - 25.0) * t) as u8);
                if t >= 1.0 {
                    done.push(id);
                }
            }
        }
        for id in done {
            self.end_fade(id);
        }
    }

    fn end_fade(&mut self, id: isize) {
        if self.fades.remove(&id).is_some() {
            let h = win::hwnd(id);
            win::set_alpha(h, 255);
            win::set_ex_style(h, win::ex_style(h) & !WS_EX_LAYERED.0);
        }
    }

    fn finish_fades(&mut self) {
        for id in self.fades.keys().copied().collect::<Vec<_>>() {
            self.end_fade(id);
        }
    }

    fn move_visible(&mut self, id: isize, visible: Rect) {
        self.hold_still(id);
        let h = win::hwnd(id);
        if win::maximized(h) || win::minimized(h) {
            win::unmaximize(h);
            std::thread::sleep(Duration::from_millis(30));
        }
        let to = win::outer_for_visible(h, visible);
        let m = &self.cfg.movement;
        if m.animate && !self.instant && self.cfg.performance != "eco" {
            self.anims.insert(id, Animation { from: win::window_rect(h), to, start: Instant::now(), ms: m.animation_ms });
        } else {
            win::set_rect(h, to);
        }
    }

    fn magnetized(&self, id: isize, r: Rect) -> Rect {
        let h = win::hwnd(id);
        let (area, _) = win::work_area(win::monitor_of(h));
        let others: Vec<Rect> = self
            .targets()
            .into_iter()
            .filter(|&o| o != id && !win::minimized(win::hwnd(o)) && !win::maximized(win::hwnd(o)))
            .map(|o| win::visible_rect(win::hwnd(o)))
            .collect();
        let m = &self.cfg.movement;
        geometry::magnet(r, area, &others, m.magnet_distance, m.gap)
    }

    // ---- modifier drag

    fn drag_move(&mut self) {
        let drag = {
            let mut g = HOOK.lock().unwrap();
            let Some(s) = g.as_mut() else { return };
            s.move_posted = false;
            s.drag
        };
        let Some(mut d) = drag else { return };
        if let Kind::Press { button } = d.kind {
            return self.swipe(d.window, button, d.now.0 - d.start.0, d.now.1 - d.start.1);
        }
        let h = win::hwnd(d.window);
        self.anims.remove(&d.window);
        self.glide = None;
        let (dx, dy) = (d.now.0 - d.start.0, d.now.1 - d.start.1);
        if dx.abs() + dy.abs() < 3 {
            return;
        }
        if win::maximized(h) {
            // pull the window out of maximized state, keeping it under the cursor
            win::unmaximize(h);
            std::thread::sleep(Duration::from_millis(40));
            let r = win::window_rect(h);
            d.rect = Rect::new(d.now.0 - r.w / 2, d.now.1 - 20, r.w, r.h);
            d.start = d.now;
            if let Some(s) = HOOK.lock().unwrap().as_mut() {
                if let Some(cur) = s.drag.as_mut() {
                    cur.rect = d.rect;
                    cur.start = d.start;
                }
            }
            win::set_rect(h, d.rect);
            return;
        }
        let r = d.rect;
        let next = match d.kind {
            Kind::Move => Rect::new(r.x + dx, r.y + dy, r.w, r.h),
            Kind::Press { .. } => return,
            Kind::Resize { left, top } => {
                let w = (r.w + if left { -dx } else { dx }).max(220);
                let ht = (r.h + if top { -dy } else { dy }).max(140);
                Rect::new(if left { r.right() - w } else { r.x }, if top { r.bottom() - ht } else { r.y }, w, ht)
            }
        };
        if matches!(d.kind, Kind::Resize { .. }) && self.scrolling() {
            // where the window is about to be, without its invisible borders
            let (o, i) = (win::window_rect(h), win::visible_rect(h));
            let seen = Rect::new(next.x + i.x - o.x, next.y + i.y - o.y, next.w - (o.w - i.w), next.h - (o.h - i.h));
            win::set_rect(h, next);
            self.follow(d.window, seen);
            // one step per screen frame, so slow apps don't fall behind a queue
            let _ = unsafe { DwmFlush() };
        } else {
            win::set_rect(h, next);
        }
        let now = Instant::now();
        if d.kind == Kind::Move {
            self.detect_shake(d.window, d.now.0, now);
        }
        self.trail.push_back((now, d.now.0, d.now.1));
        while self.trail.front().is_some_and(|p| now - p.0 > Duration::from_millis(90)) {
            self.trail.pop_front();
        }
    }

    fn drag_end(&mut self) {
        self.drag_move();
        let Some(d) = HOOK.lock().unwrap().as_mut().and_then(|s| s.drag.take()) else { return };
        let trail = std::mem::take(&mut self.trail);
        let h = win::hwnd(d.window);
        let (dx, dy) = (d.now.0 - d.start.0, d.now.1 - d.start.1);
        if dx.abs() + dy.abs() >= 20 && !matches!(d.kind, Kind::Press { .. }) {
            (self.emit)(Event::Did(if d.kind == Kind::Move { "move" } else { "resize" }.into()));
        }
        self.shake = (0, 0, VecDeque::new(), false);
        if let Kind::Press { button } = d.kind {
            return self.press_end(d.window, button);
        }
        if d.kind == Kind::Move && self.cfg.tiling.auto && dx.abs() + dy.abs() >= 3 {
            return self.drop_tiled(d.window, d.now.0, d.now.1);
        }
        if matches!(d.kind, Kind::Resize { .. }) && self.scrolling() {
            self.keep_width(d.window);
            return self.auto_tile(true);
        }
        if d.kind != Kind::Move || dx.abs() + dy.abs() < 3 {
            if d.kind == Kind::Move {
                win::activate(h);
            }
            return;
        }
        let m = self.cfg.movement.clone();
        let (area, _) = win::work_area(win::monitor_at(d.now.0, d.now.1));
        if m.edge_snap {
            if let Some(zone) = geometry::edge_zone(d.now.0, d.now.1, area, m.gap) {
                self.move_visible(d.window, zone);
                (self.emit)(Event::Did("snap".into()));
                self.chime("snap");
                return;
            }
        }
        if m.throw_windows {
            if let (Some(a), Some(b)) = (trail.front(), trail.back()) {
                let t = (b.0 - a.0).as_secs_f64();
                if t > 0.01 && b.0.elapsed() < Duration::from_millis(80) {
                    let (vx, vy) = ((b.1 - a.1) as f64 / t, (b.2 - a.2) as f64 / t);
                    if vx.hypot(vy) > 900.0 {
                        let r = win::window_rect(h);
                        self.glide = Some(Glide { window: d.window, x: r.x as f64, y: r.y as f64, vx, vy, last: Instant::now() });
                        return;
                    }
                }
            }
        }
        if m.magnet {
            let now = win::visible_rect(h);
            let to = self.magnetized(d.window, now);
            if to != now {
                self.move_visible(d.window, to);
            }
        }
    }

    fn step_glide(&mut self) {
        let Some(mut g) = self.glide.take() else { return };
        let h = win::hwnd(g.window);
        if !win::is_app_window(h) {
            return;
        }
        let dt = g.last.elapsed().as_secs_f64().min(0.05);
        g.last = Instant::now();
        g.x += g.vx * dt;
        g.y += g.vy * dt;
        let decay = (-(1.0 + self.cfg.movement.friction as f64 / 12.0) * dt).exp();
        g.vx *= decay;
        g.vy *= decay;
        let r = win::window_rect(h);
        let (area, _) = win::work_area(win::monitor_of(h));
        // bounce off the screen edges so a window can't be thrown out of reach
        let (max_x, max_y) = ((area.right() - r.w).max(area.x), (area.bottom() - r.h).max(area.y));
        if g.x < area.x as f64 || g.x > max_x as f64 {
            g.x = g.x.clamp(area.x as f64, max_x as f64);
            g.vx *= -0.5;
        }
        if g.y < area.y as f64 || g.y > max_y as f64 {
            g.y = g.y.clamp(area.y as f64, max_y as f64);
            g.vy *= -0.5;
        }
        win::set_rect(h, Rect::new(g.x as i32, g.y as i32, r.w, r.h));
        if g.vx.hypot(g.vy) > 40.0 {
            self.glide = Some(g);
        }
    }

    fn wheel(&mut self, id: isize, delta: isize) {
        let up = delta > 0;
        if self.scrolling() && down(VK_SHIFT) {
            let (x, y) = win::cursor();
            let key = win::monitor_at(x, y).0 as isize;
            if let Some(&at) = self.ribbon.focus.get(&key) {
                self.column_action(if up { "focus_left" } else { "focus_right" }, at);
            }
            return;
        }
        match self.cfg.gestures.wheel.as_str() {
            "opacity" => self.change_opacity(id, up),
            "volume" => keys::tap(&[if up { VK_VOLUME_UP } else { VK_VOLUME_DOWN }]),
            "desktops" => self.action(if up { "desktop_prev" } else { "desktop_next" }),
            "monitor" => self.action_on("next_monitor", id),
            "focus" => self.action(if up { "focus_left" } else { "focus_right" }),
            _ => {}
        }
    }

    fn change_opacity(&mut self, id: isize, up: bool) {
        let current = self.wheel_opacity.get(&id).copied().unwrap_or_else(|| win::alpha(win::hwnd(id)).unwrap_or(255));
        let next = (current as i32 + if up { 13 } else { -13 }).clamp(50, 255) as u8;
        self.wheel_opacity.insert(id, next);
        self.apply_looks();
    }

    /// Never heard over a game or anything else filling the screen.
    fn chime(&self, kind: &str) {
        if !self.paused() && !win::is_fullscreen(win::foreground()) {
            sound::play(&self.cfg.sounds, kind);
        }
    }

    fn gesture(&mut self, action: &str, id: isize) {
        (self.emit)(Event::Did("swipe".into()));
        self.instant = self.cfg.gestures.instant;
        self.action_on(action, id);
        self.instant = false;
    }

    /// Call before showing or moving a window, so Windows does not animate it.
    fn hold_still(&mut self, id: isize) {
        if self.instant {
            win::set_transitions(win::hwnd(id), false);
            self.still.push((id, Instant::now()));
        }
    }

    /// Gives transitions back once the change has long happened.
    fn release_still(&mut self, all: bool) {
        self.still.retain(|&(id, since)| {
            let keep = !all && since.elapsed() < Duration::from_millis(500);
            if !keep {
                win::set_transitions(win::hwnd(id), true);
            }
            keep
        });
    }

    /// Acts as soon as a held button has travelled far enough, without waiting
    /// for the release.
    fn swipe(&mut self, id: isize, button: u8, dx: i32, dy: i32) {
        let g = &self.cfg.gestures;
        let far = dx.abs().max(dy.abs()) >= g.swipe_distance;
        if self.swiped || !far || ["middle", "side1", "side2"][button as usize - 3] != g.swipe_button {
            return;
        }
        let action = match (dx.abs() > dy.abs(), dx > 0, dy > 0) {
            (true, true, _) => &g.swipe_right,
            (true, false, _) => &g.swipe_left,
            (false, _, true) => &g.swipe_down,
            _ => &g.swipe_up,
        }
        .clone();
        self.swiped = true;
        self.gesture(&action, id);
    }

    /// Released without having swiped: it was a click.
    fn press_end(&mut self, id: isize, button: u8) {
        if std::mem::take(&mut self.swiped) {
            return;
        }
        let g = &self.cfg.gestures;
        let action = [&self.cfg.movement.middle_click, &g.side1, &g.side2][button as usize - 3].clone();
        self.gesture(&action, id);
    }

    fn detect_shake(&mut self, id: isize, x: i32, now: Instant) {
        let (last, dir, turns, fired) = &mut self.shake;
        if (x - *last).abs() < 14 {
            return;
        }
        let new_dir = (x - *last).signum();
        if *dir != 0 && new_dir != *dir {
            turns.push_back(now);
        }
        (*last, *dir) = (x, new_dir);
        while turns.front().is_some_and(|t| now - *t > Duration::from_millis(900)) {
            turns.pop_front();
        }
        if turns.len() >= 4 && !*fired {
            *fired = true;
            let a = self.cfg.gestures.shake.clone();
            self.gesture(&a, id);
        }
    }

    // ---- auto tiling

    fn can_tile(&self, id: isize) -> bool {
        let h = win::hwnd(id);
        !win::minimized(h) && !win::maximized(h) && !win::is_fullscreen(h) && self.belongs(id)
    }

    /// A window that has a place in the arrangement, whatever its state now. A
    /// minimized or maximized one keeps its column until it is closed.
    fn belongs(&self, id: isize) -> bool {
        let h = win::hwnd(id);
        let exe = self.exe(id);
        win::style(h) & WS_THICKFRAME.0 != 0
            && win::ex_style(h) & WS_EX_TOPMOST.0 == 0
            && unsafe { GetWindow(h, GW_OWNER) }.map_or(true, |o| o.0.is_null())
            && !self.cfg.rules.iter().any(|r| r.float && r.exe.eq_ignore_ascii_case(&exe))
    }

    fn scrolling(&self) -> bool {
        self.cfg.tiling.auto && self.cfg.tiling.kind == "scroll"
    }

    /// The part of a monitor that whole columns are laid out in.
    fn view(&self, m: HMONITOR) -> Rect {
        geometry::column_area(win::work_area(m).0, self.cfg.tiling.peek)
    }

    /// The columns on a monitor that can be seen or scrolled to, left to right.
    fn row(&self, home: isize) -> Vec<isize> {
        self.tile_order
            .iter()
            .copied()
            .filter(|i| self.ribbon.home.get(i) == Some(&home) && !win::minimized(win::hwnd(*i)))
            .collect()
    }

    /// The user resized a column: remember how wide they made it.
    fn keep_width(&mut self, id: isize) {
        let h = win::hwnd(id);
        if win::maximized(h) {
            return;
        }
        let area = self.view(win::monitor_of(h));
        let gap = self.cfg.movement.gap;
        let w = win::visible_rect(h).w;
        let pct = ((w + gap) * 100 + (area.w - gap) / 2) / (area.w - gap).max(1);
        // two columns share the screen: the neighbour takes whatever is left
        if let Some((other, _)) = self.pair(id) {
            let (mine, theirs) = geometry::share(pct, area.w, gap);
            self.ribbon.widths.insert(id, mine);
            self.ribbon.widths.insert(other, theirs);
        } else {
            self.ribbon.widths.insert(id, pct.clamp(25, 100) as u8);
        }
    }

    /// The only other column on this window's monitor, and whether it is to the right.
    fn pair(&self, id: isize) -> Option<(isize, bool)> {
        let home = self.ribbon.home.get(&id)?;
        match self.row(*home)[..] {
            [a, b] if a == id => Some((b, true)),
            [a, b] if b == id => Some((a, false)),
            _ => None,
        }
    }

    /// While one of two columns is being resized, the other fills the space left
    /// over. `mine` is the visible rectangle of the one under the mouse.
    fn follow(&mut self, id: isize, mine: Rect) {
        let Some((other, right)) = self.pair(id) else { return };
        let gap = self.cfg.movement.gap;
        let area = self.view(win::monitor_of(win::hwnd(id))).shrink(gap);
        let (x, w) = if right {
            let x = (mine.right() + gap).min(area.right() - geometry::MIN_COLUMN);
            (x, area.right() - x)
        } else {
            let end = (mine.x - gap).max(area.x + geometry::MIN_COLUMN);
            (area.x, end - area.x)
        };
        let h = win::hwnd(other);
        let to = win::outer_for_visible(h, Rect::new(x, area.y, w, area.h));
        if to != win::window_rect(h) {
            self.anims.remove(&other);
            win::set_rect(h, to);
        }
    }

    /// The same for a drag on the window's own border, which Windows runs itself.
    fn follow_border_drag(&mut self) {
        let Some((id, before)) = self.move_start else { return };
        if !self.scrolling() || !down(VK_LBUTTON) || win::maximized(win::hwnd(id)) {
            return;
        }
        let now = win::visible_rect(win::hwnd(id));
        if (now.w, now.h) != (before.w, before.h) {
            self.follow(id, now);
        }
    }

    /// Lays out each monitor's row of columns around its focused window.
    fn arrange_ribbon(&mut self, force: bool, focus: Option<isize>) {
        let now: Vec<isize> = self.targets().into_iter().filter(|&i| self.belongs(i)).collect();
        // a dialog or popup stands for the window it belongs to
        let front = win::foreground();
        let fg = focus.unwrap_or_else(|| win::id(win::root_owner(front)));
        self.tile_order.retain(|i| now.contains(i));
        for &i in now.iter().rev() {
            if !self.tile_order.contains(&i) {
                // a new window opens to the right of the one in use
                let after = self.ribbon.focus.values().filter_map(|f| self.tile_order.iter().position(|o| o == f)).max();
                self.tile_order.insert(after.map_or(self.tile_order.len(), |p| p + 1), i);
            }
        }
        let monitors = win::monitors();
        for &id in &self.tile_order {
            let known = self.ribbon.home.get(&id).is_some_and(|h| monitors.iter().any(|m| m.0 as isize == *h));
            if !known || !(self.ribbon.is_parked(id) || win::minimized(win::hwnd(id))) {
                self.ribbon.home.insert(id, win::monitor_of(win::hwnd(id)).0 as isize);
            }
        }
        let gap = self.cfg.movement.gap;
        // Which column each monitor is on. Clicking the taskbar or the desktop
        // leaves it alone, so nothing moves.
        for &m in &monitors {
            let key = m.0 as isize;
            let list = self.row(key);
            if list.contains(&fg) {
                self.ribbon.focus.insert(key, fg);
            } else if let Some(&old) = self.ribbon.focus.get(&key) {
                let before = self.ribbon.rows.get(&key).map(Vec::as_slice).unwrap_or(&[]);
                if let (false, Some(next)) = (list.contains(&old), geometry::successor(before, old, &list)) {
                    self.ribbon.focus.insert(key, next);
                }
            }
        }
        let mut sig: Vec<(isize, isize)> = self
            .tile_order
            .iter()
            .filter(|&&i| !win::minimized(win::hwnd(i)))
            .map(|&i| (i, self.ribbon.home[&i]))
            .collect();
        sig.sort_unstable();
        let mut focused: Vec<(isize, isize)> = self.ribbon.focus.iter().map(|(&m, &f)| (f, !m)).collect();
        focused.sort_unstable();
        sig.extend(focused);
        let changed = force || sig != self.tiled;
        if changed {
            for &m in &monitors {
                self.arrange_row(m, &monitors, gap, !force);
            }
            self.tiled = sig;
        }
        // a dialog opened by a column that was out of view starts out there too
        if win::id(front) != fg && win::is_app_window(front) && win::window_rect(front).x < -10000 {
            let area = win::work_area(win::monitor_of(win::hwnd(fg))).0;
            let r = win::window_rect(front);
            win::set_rect(front, Rect::new(area.x + (area.w - r.w) / 2, area.y + (area.h - r.h) / 2, r.w, r.h));
        }
    }

    fn arrange_row(&mut self, m: HMONITOR, monitors: &[HMONITOR], gap: i32, hold: bool) {
        let key = m.0 as isize;
        let list = self.row(key);
        self.ribbon.rows.insert(key, list.clone());
        if list.is_empty() {
            return;
        }
        let at = self.ribbon.focus.get(&key).and_then(|f| list.iter().position(|i| i == f)).unwrap_or(0);
        let default = self.cfg.tiling.column_width.clamp(25, 100);
        let widths: Vec<u8> = list.iter().map(|i| self.ribbon.widths.get(i).copied().unwrap_or(default)).collect();
        let full = win::work_area(m).1;
        let keep = self.ribbon.spot.get(&key).filter(|s| hold && s.0 == list[at]).map(|s| s.1);
        let offset = self.ribbon.offsets.get(&key).copied().unwrap_or(0);
        let (rects, offset) = geometry::ribbon(&widths, at, self.view(m), gap, offset, keep);
        self.ribbon.offsets.insert(key, offset);
        self.ribbon.spot.insert(key, (list[at], rects[at].x));
        let mut covering = false;
        let mut placed = vec![];
        for (&id, r) in list.iter().zip(rects) {
            // a maximized window keeps its column but is left as it is
            if win::maximized(win::hwnd(id)) || win::is_fullscreen(win::hwnd(id)) {
                covering |= id != list[at];
                continue;
            }
            let seen = r.x < full.right() && r.right() > full.x;
            // never let a column spill onto the next monitor
            let spills = monitors.iter().filter(|&&o| o != m).any(|&o| {
                let other = win::work_area(o).1;
                r.x < other.right() && r.right() > other.x && r.y < other.bottom() && r.bottom() > other.y
            });
            if !seen || spills {
                self.anims.remove(&id);
                self.hold_still(id);
                self.ribbon.park(id, win::outer_for_visible(win::hwnd(id), r));
                continue;
            }
            placed.push(id);
            if self.ribbon.is_parked(id) {
                // jump in: gliding from the parking spot would cross every screen
                self.anims.remove(&id);
                self.hold_still(id);
                win::set_rect(win::hwnd(id), win::outer_for_visible(win::hwnd(id), r));
                self.ribbon.shown(id);
            } else {
                self.move_visible(id, r);
            }
        }
        // the columns in view must not hide behind a maximized one
        if covering {
            for id in placed {
                win::raise(win::hwnd(id));
            }
        }
    }

    /// Focus, reorder or resize columns. False if `a` is not one of those.
    fn column_action(&mut self, a: &str, id: isize) -> bool {
        let step: isize = match a {
            "focus_left" | "swap_left" => -1,
            "focus_right" | "swap_right" => 1,
            "column_width" => 0,
            _ => return false,
        };
        let Some(&home) = self.ribbon.home.get(&id) else { return false };
        let row = self.row(home);
        let Some(at) = row.iter().position(|&i| i == id) else { return false };
        if a == "column_width" {
            let now = self.ribbon.widths.get(&id).copied().unwrap_or(self.cfg.tiling.column_width);
            self.ribbon.widths.insert(id, ribbon::next_step(now));
            self.arrange_ribbon(true, Some(id));
            return true;
        }
        let Some(&other) = row.get((at as isize + step).max(0) as usize).filter(|&&o| o != id) else { return true };
        if a.starts_with("focus") {
            self.arrange_ribbon(true, Some(other));
            win::activate(win::hwnd(other));
        } else {
            let of = |x| self.tile_order.iter().position(|&o| o == x);
            if let (Some(a), Some(b)) = (of(id), of(other)) {
                self.tile_order.swap(a, b);
                self.arrange_ribbon(true, Some(id));
            }
        }
        true
    }

    fn auto_tile(&mut self, force: bool) {
        let dragging = HOOK.lock().unwrap().as_ref().is_some_and(|s| s.drag.is_some());
        if dragging || self.move_start.is_some() || down(VK_LBUTTON) {
            return;
        }
        if self.scrolling() {
            return self.arrange_ribbon(force, None);
        }
        let now: Vec<isize> = self.targets().into_iter().filter(|&i| self.can_tile(i)).collect();
        self.tile_order.retain(|i| now.contains(i));
        for &i in now.iter().rev() {
            if !self.tile_order.contains(&i) {
                self.tile_order.push(i);
            }
        }
        let screen = |i: isize| win::monitor_of(win::hwnd(i)).0 as isize;
        let mut sig: Vec<(isize, isize)> = self.tile_order.iter().map(|&i| (i, screen(i))).collect();
        sig.sort_unstable();
        if !force && sig == self.tiled {
            return;
        }
        for m in win::monitors() {
            let list: Vec<isize> = self.tile_order.iter().copied().filter(|&i| win::monitor_of(win::hwnd(i)) == m).collect();
            let (area, _) = win::work_area(m);
            for (i, r) in list.iter().zip(geometry::tile(&self.cfg.tiling.kind, list.len(), area, self.cfg.movement.gap)) {
                self.move_visible(*i, r);
            }
        }
        self.tiled = sig;
    }

    /// A tiled window was dropped: trade places with the one under the cursor.
    fn drop_tiled(&mut self, id: isize, x: i32, y: i32) {
        let under = self.tile_order.iter().position(|&o| {
            let r = win::visible_rect(win::hwnd(o));
            o != id && x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
        });
        if let (Some(a), Some(b)) = (self.tile_order.iter().position(|&o| o == id), under) {
            self.tile_order.swap(a, b);
        }
        if self.scrolling() {
            self.keep_width(id);
        }
        self.auto_tile(true);
    }

    // ---- hot corners

    fn hot_corners(&mut self) {
        let c = &self.cfg.corners;
        if !c.enabled || down(VK_LBUTTON) || down(VK_RBUTTON) {
            self.corner = None;
            return;
        }
        let (x, y) = win::cursor();
        let (_, f) = win::work_area(win::monitor_at(x, y));
        let near = |a: i32, b: i32| (a - b).abs() <= 2;
        let (l, r, t, b) = (near(x, f.x), near(x, f.right() - 1), near(y, f.y), near(y, f.bottom() - 1));
        let hit = [(l && t, &c.top_left), (r && t, &c.top_right), (l && b, &c.bottom_left), (r && b, &c.bottom_right)]
            .iter()
            .position(|(on, a)| *on && !a.is_empty());
        let Some(i) = hit else {
            self.corner = None;
            return;
        };
        match self.corner {
            Some((j, since, fired)) if j == i => {
                if !fired && since.elapsed() >= Duration::from_millis(c.delay_ms as u64) {
                    let a = [&c.top_left, &c.top_right, &c.bottom_left, &c.bottom_right][i].clone();
                    self.corner = Some((i, since, true));
                    self.action(&a);
                }
            }
            _ => self.corner = Some((i, Instant::now(), false)),
        }
    }

    // ---- actions

    fn action(&mut self, a: &str) {
        let fg = win::id(win::foreground());
        self.action_on(a, fg);
    }

    fn action_on(&mut self, a: &str, id: isize) {
        // the program's name and window kind only, never its title
        let kind = a.split(':').next().unwrap_or(a);
        step(format!("action {kind} on {} {}", self.exe(id), win::class_name(win::hwnd(id))));
        match a {
            "palette" => return (self.emit)(Event::ShowPalette),
            "restore_all" => return self.command(Command::RestoreAll),
            "wallpaper_toggle" => return (self.emit)(Event::ToggleWallpaper),
            "wallpaper_next" => return (self.emit)(Event::NextWallpaper),
            "wallpaper_picker" => return (self.emit)(Event::OpenPicker),
            "control_panel" => return (self.emit)(Event::TogglePanel),
            "dashboard" => return (self.emit)(Event::ToggleDashboard),
            "switcher" if !self.paused() => return switcher::open_sticky(),
            "" => return,
            _ => {}
        }
        if self.paused() {
            return;
        }
        if keys::system_action(a) {
            if matches!(a, "desktop_prev" | "desktop_next" | "task_view" | "show_desktop") {
                self.chime("swipe");
            }
            return;
        }
        if let Some(target) = a.strip_prefix("run:") {
            return keys::open(target);
        }
        if a == "auto_tile" {
            return (self.emit)(Event::ToggleAutoTile);
        }
        if a == "scroll_tiling" {
            return (self.emit)(Event::ToggleScroll);
        }
        if self.scrolling() && self.column_action(a, id) {
            return;
        }
        if let Some(name) = a.strip_prefix("layout:") {
            return self.apply_layout(name);
        }
        let h = win::hwnd(id);
        let usable = win::is_app_window(h) && !self.is_ignored(id) && win::pid(h) != std::process::id();
        let gap = self.cfg.movement.gap;
        let monitor = if usable { win::monitor_of(h) } else {
            let (x, y) = win::cursor();
            win::monitor_at(x, y)
        };
        let (area, _) = win::work_area(monitor);
        if let Some(kind) = a.strip_prefix("tile_") {
            let list: Vec<isize> = self
                .targets()
                .into_iter()
                .filter(|&i| !win::minimized(win::hwnd(i)) && win::monitor_of(win::hwnd(i)) == monitor)
                .collect();
            for (i, r) in list.iter().zip(geometry::tile(kind, list.len(), area, gap)) {
                self.move_visible(*i, r);
            }
            self.chime("snap");
            return;
        }
        if a == "minimize_all" {
            self.chime("minimize");
            for i in self.targets() {
                self.hold_still(i);
                win::minimize(win::hwnd(i));
            }
            return;
        }
        if !usable {
            // focus can start from the desktop
            if let Some(dir) = a.strip_prefix("focus_") {
                self.toward(id, dir, false);
            }
            return;
        }
        if let Some(dir) = a.strip_prefix("focus_") {
            return self.toward(id, dir, false);
        }
        if let Some(dir) = a.strip_prefix("swap_") {
            return self.toward(id, dir, true);
        }
        if let Some(corner) = a.strip_prefix("quarter_") {
            let q = geometry::tile("grid", 4, area, gap);
            let i = ["tl", "tr", "bl", "br"].iter().position(|c| *c == corner).unwrap_or(0);
            self.chime("snap");
            return self.move_visible(id, q[i]);
        }
        let halves = geometry::tile("columns", 2, area, gap);
        match a {
            "snap_left" | "snap_right" | "center" | "next_monitor" => self.chime("snap"),
            "maximize" => self.chime("maximize"),
            "minimize" | "minimize_others" => self.chime("minimize"),
            "close" => self.chime("close"),
            _ => {}
        }
        match a {
            "snap_left" => self.move_visible(id, halves[0]),
            "snap_right" => self.move_visible(id, halves[1]),
            "maximize" => {
                self.hold_still(id);
                win::toggle_maximize(h)
            }
            "minimize" => {
                self.hold_still(id);
                win::minimize(h)
            }
            "close" => {
                if self.cfg.animations.close && self.start_fade(id, self.cfg.animations.duration_ms, true) {
                } else {
                    win::close(h)
                }
            }
            "opacity_up" => self.change_opacity(id, true),
            "opacity_down" => self.change_opacity(id, false),
            "minimize_others" => {
                for i in self.targets() {
                    if i != id {
                        win::minimize(win::hwnd(i));
                    }
                }
            }
            "pip" => pip::toggle(id),
            // the browser's own pop-out, which also shows protected video
            "video_pip" => {
                if self.procs.get(&win::pid(h)).is_some_and(|exe| exe.eq_ignore_ascii_case("firefox.exe")) {
                    win::activate(h);
                    keys::firefox_pip();
                } else {
                    pip::toggle(id);
                }
            }
            "center" => {
                let (w, ht) = (area.w * 2 / 3, area.h * 3 / 4);
                self.move_visible(id, Rect::new(area.x + (area.w - w) / 2, area.y + (area.h - ht) / 2, w, ht));
            }
            "topmost" => {
                let on = win::ex_style(h) & WS_EX_TOPMOST.0 == 0;
                win::set_topmost(h, on);
            }
            "next_monitor" => {
                let all = win::monitors();
                if let Some(i) = all.iter().position(|&m| m == monitor) {
                    let (to, _) = win::work_area(all[(i + 1) % all.len()]);
                    if all.len() > 1 {
                        let r = win::visible_rect(h);
                        let scale = |v: i32, a: i32, b: i32| (v as i64 * b as i64 / a.max(1) as i64) as i32;
                        self.move_visible(id, Rect::new(
                            to.x + scale(r.x - area.x, area.w, to.w),
                            to.y + scale(r.y - area.y, area.h, to.h),
                            r.w.min(to.w),
                            r.h.min(to.h),
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    /// Focus (or swap places with) the window lying in a direction.
    fn toward(&mut self, id: isize, dir: &str, swap: bool) {
        let h = win::hwnd(id);
        let list: Vec<isize> = self.targets().into_iter().filter(|&i| i != id && !win::minimized(win::hwnd(i))).collect();
        let rects: Vec<Rect> = list.iter().map(|&i| win::visible_rect(win::hwnd(i))).collect();
        let from = win::visible_rect(h);
        let Some(i) = geometry::neighbor(from, &rects, dir) else { return };
        if !swap {
            return win::activate(win::hwnd(list[i]));
        }
        let a = self.tile_order.iter().position(|&o| o == id);
        let b = self.tile_order.iter().position(|&o| o == list[i]);
        if let (Some(a), Some(b)) = (a, b) {
            self.tile_order.swap(a, b);
        }
        self.move_visible(id, rects[i]);
        self.move_visible(list[i], from);
    }

    fn apply_layout(&mut self, name: &str) {
        let Some(layout) = self.cfg.layouts.iter().find(|l| l.name == name).cloned() else { return };
        let mut free = self.targets();
        let screens: Vec<Rect> = win::monitors().into_iter().map(|m| win::work_area(m).0).collect();
        for saved in layout.windows {
            let found = free.iter().position(|&i| self.exe(i) == saved.exe && win::class_name(win::hwnd(i)) == saved.class);
            let [x, y, w, h] = saved.rect;
            // skip spots that are off every screen, e.g. a monitor since unplugged
            let visible = screens.iter().any(|s| x < s.right() && x + w > s.x && y < s.bottom() && y + h > s.y);
            if let (Some(p), true) = (found, visible) {
                let id = free.remove(p);
                self.move_visible(id, Rect::new(x, y, w, h));
            }
        }
    }
}

/// Keeps a small record of hook trouble in the settings folder.
fn note_hook(what: &str) {
    use std::io::Write;
    let path = config::dir().join("hook.log");
    let fresh = std::fs::metadata(&path).is_ok_and(|m| m.len() > 64 * 1024);
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if fresh {
        let _ = std::fs::remove_file(&path);
    }
    let file = std::fs::OpenOptions::new().create(true).append(true).open(path);
    if let Ok(mut f) = file {
        let _ = writeln!(f, "{secs} {what}");
    }
}

/// Saves a layout into the config, replacing one of the same name.
pub fn store_layout(cfg: &mut Config, layout: Layout) {
    cfg.layouts.retain(|l| l.name != layout.name);
    cfg.layouts.push(layout);
    let _ = config::save(cfg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkeys_all_parse() {
        for h in Config::default().hotkeys {
            assert!(parse_keys(&h.keys).is_some(), "{}", h.keys);
        }
        assert!(parse_keys("a").is_none());
        assert!(parse_keys("ctrl+f13").is_some());
        assert!(parse_keys("ctrl+nope").is_none());
    }
}
