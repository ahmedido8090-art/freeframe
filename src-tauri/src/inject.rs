//! Glass for Windows' own interface: the Start menu, quick settings, the Settings
//! app and Calculator. Windows loads a small module into those programs through
//! its interface inspection API (see payload/glass.cpp).
//!
//! The list below is the whole list. Nothing else is ever touched, so games,
//! anti-cheat, password managers and browsers cannot be reached by this.

use crate::config::{self, Config};
use crate::{glass, win};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{s, w, GUID, HRESULT, PCWSTR, HSTRING};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

const MODULE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass.dll"));
/// The same value is in payload/glass.cpp.
const CLSID: GUID = GUID::from_u128(0x6f3b1e52_9c1d_4c7a_9e55_2b7a0d4f8a11);
const NOT_READY: u32 = 0x8007_0490;

struct Target {
    exe: &'static str,
    /// the background elements to repaint
    names: &'static str,
    /// Windows restarts it at once, so ending it is how its look is undone
    shell: bool,
}

const TARGETS: [Target; 4] = [
    Target { exe: "StartMenuExperienceHost.exe", names: "AcrylicBorder", shell: true },
    Target { exe: "ShellHost.exe", names: "ControlCenterRegion", shell: true },
    Target { exe: "SystemSettings.exe", names: "RootGrid", shell: false },
    Target { exe: "CalculatorApp.exe", names: "LayoutRoot", shell: false },
];

static GAME: AtomicBool = AtomicBool::new(false);
static QUIT: AtomicBool = AtomicBool::new(false);
/// held while loading or undoing, so quitting cannot cross a load in progress
static WORKING: Mutex<()> = Mutex::new(());
static PROBLEM: Mutex<String> = Mutex::new(String::new());
/// what has the module, by process id
static LOADED: Mutex<Option<HashMap<u32, Loaded>>> = Mutex::new(None);

struct Loaded {
    target: usize,
    settings: String,
    at: Instant,
}

/// Ids of our shell targets, kept on disk so a killed Freeframe can still undo.
const MARKER: &str = "glass.hosts";

pub fn set_game(game: bool) {
    GAME.store(game, Ordering::Relaxed);
}

/// Why something is not getting glass, or nothing.
pub fn problem() -> String {
    PROBLEM.lock().unwrap().clone()
}

/// What the module should paint with, or None while the feature is off.
fn wanted(c: &Config) -> Option<String> {
    if !c.deep_glass || glass::style(c) != "glass" || GAME.load(Ordering::Relaxed) {
        return None;
    }
    let dark = glass::dark(c);
    let rgb = match crate::looks::colorref(&c.wallpaper.colors[0]) {
        // the wallpaper's color, darkened or lightened so text stays readable
        Some(v) if c.match_wallpaper => {
            let mix = |ch: u32| if dark { ch * 45 / 100 } else { 255 - (255 - ch) * 35 / 100 };
            (mix(v & 255) << 16) | (mix((v >> 8) & 255) << 8) | mix((v >> 16) & 255)
        }
        _ => {
            if dark { 0x1e1b17 } else { 0xf5f1e8 }
        }
    };
    Some(format!("rgb={rgb:06x};tint={}", c.deep_tint.min(90)))
}

fn module_file() -> std::io::Result<PathBuf> {
    let hash: String = Sha256::digest(MODULE).iter().take(6).map(|b| format!("{b:02x}")).collect();
    let dir = config::dir().join("glass");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("glass-{hash}.dll"));
    if std::fs::read(&path).ok().as_deref() != Some(MODULE) {
        std::fs::write(&path, MODULE)?;
    }
    // sandboxed apps may read and run this one file
    let _ = std::process::Command::new("icacls")
        .arg(&path)
        .args(["/grant", "*S-1-15-2-1:(RX)"])
        .creation_flags(0x0800_0000) // no console window
        .output();
    Ok(path)
}

type Initialize = unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, GUID, PCWSTR) -> HRESULT;

/// Asks Windows to load the module into one process. Err carries the HRESULT.
fn load(pid: u32, module: &Path, data: &str) -> Result<(), u32> {
    let init: Initialize = unsafe {
        let xaml = LoadLibraryW(w!("Windows.UI.Xaml.dll")).map_err(|e| e.code().0 as u32)?;
        let address = GetProcAddress(xaml, s!("InitializeXamlDiagnosticsEx")).ok_or(1u32)?;
        std::mem::transmute::<unsafe extern "system" fn() -> isize, Initialize>(address)
    };
    let module = HSTRING::from(module.as_os_str());
    let data = HSTRING::from(data);
    let mut last = NOT_READY;
    for n in 1..100 {
        let name = HSTRING::from(format!("VisualDiagConnection{n}"));
        let hr = unsafe {
            init(PCWSTR(name.as_ptr()), pid, w!(""), PCWSTR(module.as_ptr()), CLSID, PCWSTR(data.as_ptr()))
        };
        if hr.is_ok() {
            return Ok(());
        }
        last = hr.0 as u32;
        // that connection name is taken; anything else will not get better
        if last != NOT_READY {
            break;
        }
    }
    Err(last)
}

fn end(pid: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(h, 0);
            let _ = CloseHandle(h);
        }
    }
}

fn save_marker(loaded: &HashMap<u32, Loaded>) {
    let shells: String = loaded
        .iter()
        .filter(|(_, l)| TARGETS[l.target].shell)
        .map(|(pid, l)| format!("{pid} {}\n", TARGETS[l.target].exe))
        .collect();
    if shells.is_empty() {
        let _ = std::fs::remove_file(config::dir().join(MARKER));
    } else {
        let _ = config::write_atomic(MARKER, &shells);
    }
}

/// Restarts the Windows processes we styled. Settings and Calculator are left
/// open; they are back to normal the next time they start.
fn undo() {
    let processes = win::processes();
    let text = std::fs::read_to_string(config::dir().join(MARKER)).unwrap_or_default();
    for line in text.lines() {
        if let Some((pid, exe)) = line.split_once(' ') {
            let Ok(pid) = pid.parse::<u32>() else { continue };
            // the id may have been reused since
            let ours = TARGETS.iter().any(|t| t.shell && t.exe == exe);
            if ours && processes.get(&pid).is_some_and(|p| p.eq_ignore_ascii_case(exe)) {
                end(pid);
            }
        }
    }
    let _ = std::fs::remove_file(config::dir().join(MARKER));
    if let Some(l) = LOADED.lock().unwrap().as_mut() {
        l.retain(|_, l| !TARGETS[l.target].shell);
    }
}

#[derive(Default)]
struct Watch {
    /// quick deaths after loading, per target
    crashes: [u32; TARGETS.len()],
    tries: HashMap<u32, u32>,
}

fn tick(cfg: &Config, watch: &mut Watch) {
    let wanted = wanted(cfg);
    let stale = {
        let loaded = LOADED.lock().unwrap();
        loaded.as_ref().is_some_and(|l| l.values().any(|l| TARGETS[l.target].shell && Some(&l.settings) != wanted.as_ref()))
    };
    // off, a game, or different colors: start the shell processes afresh
    if stale || (wanted.is_none() && config::dir().join(MARKER).exists()) {
        undo();
    }
    let Some(settings) = wanted else {
        watch.crashes = Default::default();
        PROBLEM.lock().unwrap().clear();
        return;
    };
    let processes = win::processes();
    let mut guard = LOADED.lock().unwrap();
    let loaded = guard.get_or_insert_with(Default::default);
    loaded.retain(|pid, l| {
        let alive = processes.get(pid).is_some_and(|p| p.eq_ignore_ascii_case(TARGETS[l.target].exe));
        // gone soon after loading, and not by our doing: count it against us
        if !alive && TARGETS[l.target].shell && l.at.elapsed() < Duration::from_secs(60) {
            watch.crashes[l.target] += 1;
        }
        alive
    });
    for (&pid, exe) in &processes {
        let Some(i) = TARGETS.iter().position(|t| exe.eq_ignore_ascii_case(t.exe)) else { continue };
        if loaded.get(&pid).is_some_and(|l| l.settings == settings) {
            continue;
        }
        if watch.crashes[i] >= 2 {
            *PROBLEM.lock().unwrap() = format!("{} closed twice after styling, so it is left alone until restart", TARGETS[i].exe);
            continue;
        }
        // a process that has only just started is not ready; give it a few goes
        let tries = watch.tries.entry(pid).or_insert(0);
        *tries += 1;
        if *tries == 1 || *tries > 8 {
            continue;
        }
        let result = module_file()
            .map_err(|e| e.to_string())
            .and_then(|m| load(pid, &m, &format!("{settings};names={}", TARGETS[i].names)).map_err(|hr| format!("{hr:#010x}")));
        match result {
            Ok(()) => {
                loaded.insert(pid, Loaded { target: i, settings: settings.clone(), at: Instant::now() });
                watch.tries.remove(&pid);
                save_marker(loaded);
                PROBLEM.lock().unwrap().clear();
            }
            Err(e) if *tries == 8 => *PROBLEM.lock().unwrap() = format!("Windows did not let {} be styled ({e})", TARGETS[i].exe),
            Err(_) => {}
        }
    }
    watch.tries.retain(|pid, _| processes.contains_key(pid));
}

/// Watches for the listed programs. Also undoes what a killed run left behind.
pub fn start(cfg: Arc<Mutex<Config>>) {
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        undo();
        let mut watch = Watch::default();
        while !QUIT.load(Ordering::Relaxed) {
            let now = cfg.lock().unwrap().clone();
            {
                let _working = WORKING.lock().unwrap();
                if !QUIT.load(Ordering::Relaxed) {
                    tick(&now, &mut watch);
                }
            }
            std::thread::sleep(Duration::from_millis(1500));
        }
    });
}

pub fn shutdown() {
    QUIT.store(true, Ordering::Relaxed);
    let _working = WORKING.lock().unwrap();
    undo();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_and_only_with_glass() {
        let mut c = Config::default();
        assert!(wanted(&c).is_none());
        c.deep_glass = true;
        assert!(wanted(&c).is_none(), "paper style");
        assert!(TARGETS.iter().all(|t| !t.names.contains(';')));
    }
}
