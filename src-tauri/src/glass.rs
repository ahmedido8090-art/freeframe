//! The glass look for our windows: Windows blurs whatever is really behind them.
//! Used by the settings window, the top bar and the desktop widgets.

use crate::config::Config;
use crate::{media, win};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{LazyLock, Mutex};
use windows::core::{s, w, BOOL};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::WindowsAndMessaging::*;

#[repr(C)]
struct Accent {
    state: u32,
    flags: u32,
    /// tint as AABBGGRR
    colour: u32,
    animation: u32,
}

#[repr(C)]
struct Attribute {
    id: u32,
    data: *mut c_void,
    size: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
/// Blur that stays on for windows that are not focused, unlike the newer backdrops.
const ACCENT_ACRYLIC: u32 = 4;

/// What was last applied to each window: (blurred, dark).
static APPLIED: LazyLock<Mutex<HashMap<isize, (bool, bool)>>> = LazyLock::new(Default::default);

/// Glass costs graphics power, so on battery everything is drawn plain.
pub fn style(cfg: &Config) -> &'static str {
    match cfg.app_style.as_str() {
        "glass" if !media::on_battery() => "glass",
        "paper" => "paper",
        _ => "lavender",
    }
}

pub fn dark(cfg: &Config) -> bool {
    match cfg.app_theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => {
            let (mut light, mut len) = (1u32, 4u32);
            let _ = unsafe {
                RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                    w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut light as *mut _ as *mut c_void), Some(&mut len))
            };
            light == 0
        }
    }
}

pub(crate) fn blur(h: HWND, on: bool, dark: bool) {
    type Set = unsafe extern "system" fn(HWND, *mut Attribute) -> BOOL;
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return };
        // not in the public headers; it has been present since Windows 10
        let Some(address) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else { return };
        let set: Set = std::mem::transmute::<unsafe extern "system" fn() -> isize, Set>(address);
        let colour = if dark { 0x3017_1b1e } else { 0x30ee_f2f6 };
        let mut accent = Accent { state: if on { ACCENT_ACRYLIC } else { ACCENT_DISABLED }, flags: 0, colour, animation: 0 };
        let mut attribute = Attribute { id: WCA_ACCENT_POLICY, data: &mut accent as *mut _ as *mut c_void, size: size_of::<Accent>() };
        let _ = set(h, &mut attribute);
    }
}

/// Blurs behind a window, or stops. `round` is for our frameless windows: Windows
/// rounds their corners and what is drawn inside fills them, so no box shows around.
pub fn apply(h: HWND, on: bool, dark: bool, round: bool) {
    let ex = win::ex_style(h);
    // the toolkit marks see-through windows as "layered", which stops both the blur
    // and the rounded corners
    if (on || round) && ex & WS_EX_LAYERED.0 != 0 {
        win::set_ex_style(h, ex & !WS_EX_LAYERED.0);
        unsafe {
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
        APPLIED.lock().unwrap().remove(&win::id(h));
    }
    let before = APPLIED.lock().unwrap().insert(win::id(h), (on, dark));
    if before == Some((on, dark)) {
        return;
    }
    blur(h, on, dark);
    // switched on for a frameless window already on screen, the blur only takes
    // once the window has been hidden and shown again
    if round && on && before.is_some_and(|(was, _)| !was) && unsafe { IsWindowVisible(h) }.as_bool() {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
            let _ = ShowWindow(h, SW_SHOWNA);
        }
    }
    if round {
        win::dwm_set(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    }
}

/// Forgets a window that is gone, since Windows may reuse its handle.
pub fn forget(h: HWND) {
    APPLIED.lock().unwrap().remove(&win::id(h));
}
