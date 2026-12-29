//! Taskbar transparency and hiding, plus the taskbar and Start switches Windows
//! itself offers in the registry. Nothing is loaded into Explorer.

use crate::{config, glass, win};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Taskbar {
    /// percent, 100 = leave as is
    pub opacity: u8,
    pub auto_hide: bool,
    pub hidden: bool,
}

impl Default for Taskbar {
    fn default() -> Self {
        Taskbar { opacity: 100, auto_hide: false, hidden: false }
    }
}

/// True once we changed something, so an untouched taskbar is never "restored".
static TOUCHED: AtomicBool = AtomicBool::new(false);
static BLURRED: AtomicBool = AtomicBool::new(false);
const MARKER: &str = "taskbar.changed";

fn bars() -> Vec<HWND> {
    let mut out = vec![];
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut after = None;
        while let Ok(h) = unsafe { FindWindowExW(None, after, class, None) } {
            out.push(h);
            after = Some(h);
        }
    }
    out
}

fn appbar(state: Option<u32>) -> u32 {
    let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    match state {
        None => unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) as u32 },
        Some(s) => {
            data.lParam = LPARAM(s as isize);
            unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
            s
        }
    }
}

fn set_bar(h: HWND, opacity: u8, hidden: bool, glass: Option<bool>) {
    // Explorer puts its own look back now and then, so this is repeated
    if let Some(dark) = glass {
        glass::blur(h, true, dark);
    } else if BLURRED.load(Ordering::Relaxed) {
        glass::blur(h, false, false);
    }
    let ex = win::ex_style(h);
    if opacity < 100 {
        if ex & WS_EX_LAYERED.0 == 0 {
            win::set_ex_style(h, ex | WS_EX_LAYERED.0);
        }
        win::set_alpha(h, (opacity.max(20) as u32 * 255 / 100) as u8);
    } else if ex & WS_EX_LAYERED.0 != 0 && TOUCHED.load(Ordering::Relaxed) {
        win::set_alpha(h, 255);
        win::set_ex_style(h, ex & !WS_EX_LAYERED.0);
    }
    unsafe {
        if IsWindowVisible(h).as_bool() == hidden {
            let _ = ShowWindowAsync(h, if hidden { SW_HIDE } else { SW_SHOWNA });
        }
    }
}

/// Called periodically: Explorer resets these now and then. `glass` is set while
/// the glass style is on, saying whether it is the dark one.
pub fn apply(t: &Taskbar, glass: Option<bool>) {
    let wanted = *t != Taskbar::default() || glass.is_some();
    if !wanted && !TOUCHED.load(Ordering::Relaxed) {
        return;
    }
    let marker = config::dir().join(MARKER);
    if wanted && !TOUCHED.swap(true, Ordering::Relaxed) {
        // remember the user's own auto-hide choice for when we undo
        let _ = std::fs::write(&marker, (appbar(None) & ABS_AUTOHIDE).to_string());
    }
    let before: u32 = std::fs::read_to_string(&marker).ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let auto = if t.auto_hide { ABS_AUTOHIDE } else { before };
    if appbar(None) & ABS_AUTOHIDE != auto {
        appbar(Some(auto));
    }
    for h in bars() {
        set_bar(h, t.opacity, t.hidden, glass);
    }
    BLURRED.store(glass.is_some(), Ordering::Relaxed);
    if !wanted {
        TOUCHED.store(false, Ordering::Relaxed);
        let _ = std::fs::remove_file(marker);
    }
}

/// Puts the taskbar back, also after a previous run that ended badly.
pub fn restore() {
    if TOUCHED.load(Ordering::Relaxed) || config::dir().join(MARKER).exists() {
        TOUCHED.store(true, Ordering::Relaxed);
        // a run that ended badly may have left the blur on
        BLURRED.store(true, Ordering::Relaxed);
        apply(&Taskbar::default(), None);
    }
}

// ---------------------------------------------------------- Windows' own switches

const ADVANCED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced";
const SEARCH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Search";

/// (name, registry key, value name, Windows' default when the value is absent)
const SWITCHES: &[(&str, &str, &str, u32)] = &[
    ("alignment", ADVANCED, "TaskbarAl", 1),
    ("search", SEARCH, "SearchboxTaskbarMode", 2),
    ("task_view", ADVANCED, "ShowTaskViewButton", 1),
    ("start_layout", ADVANCED, "Start_Layout", 0),
    ("start_tips", ADVANCED, "Start_IrisRecommendations", 1),
    ("start_recent", ADVANCED, "Start_TrackDocs", 1),
];

fn read(key: &str, value: &str) -> Option<u32> {
    let (mut data, mut len) = (0u32, 4u32);
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(value), RRF_RT_REG_DWORD, None,
            Some(&mut data as *mut _ as *mut _), Some(&mut len))
    }
    .is_ok()
    .then_some(data)
}

pub fn switches() -> std::collections::HashMap<&'static str, u32> {
    SWITCHES.iter().map(|&(name, key, value, default)| (name, read(key, value).unwrap_or(default))).collect()
}

/// Changes one of the listed Windows settings, the same value Settings writes.
pub fn set_switch(name: &str, data: u32) -> Result<(), String> {
    let &(_, key, value, _) = SWITCHES.iter().find(|s| s.0 == name).ok_or("unknown setting")?;
    if data > 2 {
        return Err("value out of range".into());
    }
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(value), REG_DWORD.0,
            Some(&data as *const _ as *const _), 4)
    }
    .ok()
    .map_err(|e| e.to_string())?;
    let area: PCWSTR = w!("TraySettings");
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(area.as_ptr() as isize),
            SMTO_ABORTIFHUNG, 300, None);
    }
    Ok(())
}
