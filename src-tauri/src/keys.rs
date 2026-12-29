//! System shortcuts Freeframe can trigger, and opening the user's chosen programs.

use windows::core::{w, HSTRING};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn key(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } } }
}

/// Presses the keys together. Modifiers the user is still holding (from the
/// gesture that got us here) are lifted first so they don't change the meaning.
pub fn tap(combo: &[VIRTUAL_KEY]) {
    let mut seq = vec![];
    for m in [VK_LMENU, VK_RMENU, VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN] {
        if unsafe { GetAsyncKeyState(m.0 as i32) } < 0 && !combo.contains(&m) {
            seq.push(key(m, KEYEVENTF_KEYUP));
        }
    }
    // these keys need the extended flag to be told apart from the number pad
    let ext = |k: VIRTUAL_KEY| {
        if matches!(k, VK_LEFT | VK_RIGHT | VK_LWIN) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) }
    };
    seq.extend(combo.iter().map(|&k| key(k, ext(k))));
    seq.extend(combo.iter().rev().map(|&k| key(k, ext(k) | KEYEVENTF_KEYUP)));
    unsafe {
        SendInput(&seq, size_of::<INPUT>() as i32);
    }
}

/// Runs actions that don't concern a particular window. False if `name` isn't one.
pub fn system_action(name: &str) -> bool {
    let combo: &[VIRTUAL_KEY] = match name {
        "show_desktop" => &[VK_LWIN, VIRTUAL_KEY(b'D' as u16)],
        "task_view" => &[VK_LWIN, VK_TAB],
        "desktop_prev" => &[VK_LWIN, VK_LCONTROL, VK_LEFT],
        "desktop_next" => &[VK_LWIN, VK_LCONTROL, VK_RIGHT],
        "screenshot" => &[VK_LWIN, VK_LSHIFT, VIRTUAL_KEY(b'S' as u16)],
        "volume_up" => &[VK_VOLUME_UP],
        "volume_down" => &[VK_VOLUME_DOWN],
        "mute" => &[VK_VOLUME_MUTE],
        "media_play" => &[VK_MEDIA_PLAY_PAUSE],
        "media_next" => &[VK_MEDIA_NEXT_TRACK],
        "media_prev" => &[VK_MEDIA_PREV_TRACK],
        "lock" => {
            unsafe {
                let _ = LockWorkStation();
            }
            return true;
        }
        _ => return false,
    };
    tap(combo);
    true
}

/// Opens a program or file the user picked for a gesture or hotkey.
/// Firefox's own shortcut for popping the video out (Ctrl+Shift+]). Keys still held
/// from our hotkey are let go first, or Firefox would see a different shortcut.
pub fn firefox_pip() {
    let key = |k: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: flags, ..Default::default() } },
    };
    let down = KEYBD_EVENT_FLAGS(0);
    let inputs = [
        key(VK_MENU, KEYEVENTF_KEYUP),
        key(VK_LWIN, KEYEVENTF_KEYUP),
        key(VK_LCONTROL, down),
        key(VK_LSHIFT, down),
        key(VK_OEM_6, down),
        key(VK_OEM_6, KEYEVENTF_KEYUP),
        key(VK_LSHIFT, KEYEVENTF_KEYUP),
        key(VK_LCONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

pub fn open(target: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL);
    }
}
