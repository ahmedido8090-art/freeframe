//! Sets the Windows accent color from the wallpaper. These are the values the
//! Settings app writes for a custom accent; the user's own are saved first and
//! put back when this is switched off or Freeframe quits.

use crate::config;
use std::collections::BTreeMap;
use std::sync::Mutex;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const DWM: &str = "Software\\Microsoft\\Windows\\DWM";
const ACCENT: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent";
const VALUES: [(&str, &str); 6] = [
    (DWM, "AccentColor"),
    (DWM, "ColorizationColor"),
    (DWM, "ColorizationAfterglow"),
    (ACCENT, "AccentColorMenu"),
    (ACCENT, "StartColorMenu"),
    (ACCENT, "AccentPalette"),
];
const BACKUP: &str = "accent.backup.json";

/// The color we last wrote, so Windows is only told when it changes.
static APPLIED: Mutex<Option<String>> = Mutex::new(None);

fn read(key: &str, name: &str) -> Option<(u32, Vec<u8>)> {
    let (mut kind, mut data, mut len) = (REG_VALUE_TYPE::default(), [0u8; 64], 64u32);
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_ANY, Some(&mut kind),
            Some(data.as_mut_ptr() as *mut _), Some(&mut len))
    }
    .is_ok()
    .then(|| (kind.0, data[..len as usize].to_vec()))
}

fn write(key: &str, name: &str, kind: u32, data: &[u8]) {
    let _ = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), kind,
            Some(data.as_ptr() as *const _), data.len() as u32)
    };
}

fn announce() {
    let what = w!("ImmersiveColorSet");
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize),
            SMTO_ABORTIFHUNG, 200, None);
        let _ = SendNotifyMessageW(HWND_BROADCAST, WM_DWMCOLORIZATIONCOLORCHANGED, WPARAM(0), LPARAM(0));
    }
}

/// Mixes toward white (positive) or black (negative).
fn shade(c: [u8; 3], by: f32) -> [u8; 3] {
    c.map(|v| {
        let to = if by > 0.0 { 255.0 } else { 0.0 };
        (v as f32 + (to - v as f32) * by.abs()).round() as u8
    })
}

/// The eight shades Windows keeps: three lighter, the color, three darker, one spare.
pub fn palette(c: [u8; 3]) -> [u8; 32] {
    let shades = [shade(c, 0.6), shade(c, 0.4), shade(c, 0.2), c, shade(c, -0.2), shade(c, -0.4), shade(c, -0.6), c];
    let mut out = [0xff; 32];
    for (i, s) in shades.iter().enumerate() {
        out[i * 4..i * 4 + 3].copy_from_slice(s);
    }
    out
}

fn parse(hex: &str) -> Option<[u8; 3]> {
    let v = crate::looks::colorref(hex)?;
    Some([v as u8, (v >> 8) as u8, (v >> 16) as u8])
}

fn set(c: [u8; 3]) {
    let abgr = |c: [u8; 3]| [c[0], c[1], c[2], 0xff];
    let argb = [c[2], c[1], c[0], 0xc4];
    let p = palette(c);
    write(DWM, "AccentColor", REG_DWORD.0, &abgr(c));
    write(DWM, "ColorizationColor", REG_DWORD.0, &argb);
    write(DWM, "ColorizationAfterglow", REG_DWORD.0, &argb);
    write(ACCENT, "AccentColorMenu", REG_DWORD.0, &abgr(c));
    write(ACCENT, "StartColorMenu", REG_DWORD.0, &abgr(shade(c, -0.2)));
    write(ACCENT, "AccentPalette", REG_BINARY.0, &p);
    announce();
}

/// Call often; does nothing unless the wanted color changed.
pub fn sync(on: bool, color: &str) {
    if !on {
        return restore();
    }
    let Some(rgb) = parse(color) else { return };
    let mut applied = APPLIED.lock().unwrap();
    if applied.as_deref() == Some(color) {
        return;
    }
    if !config::dir().join(BACKUP).exists() {
        let saved: BTreeMap<&str, (u32, Vec<u8>)> =
            VALUES.iter().filter_map(|&(k, n)| read(k, n).map(|v| (n, v))).collect();
        // without a copy of the user's colors, change nothing
        let Ok(text) = serde_json::to_string(&saved) else { return };
        if config::write_atomic(BACKUP, &text).is_err() {
            return;
        }
    }
    set(rgb);
    *applied = Some(color.to_string());
}

/// Puts the user's own colors back, also after a run that ended badly.
pub fn restore() {
    let path = config::dir().join(BACKUP);
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let Ok(saved) = serde_json::from_str::<BTreeMap<String, (u32, Vec<u8>)>>(&text) else { return };
    for (key, name) in VALUES {
        if let Some((kind, data)) = saved.get(name) {
            write(key, name, *kind, data);
        }
    }
    announce();
    let _ = std::fs::remove_file(path);
    *APPLIED.lock().unwrap() = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_runs_from_light_to_dark() {
        let p = palette([100, 150, 200]);
        assert_eq!(&p[12..16], &[100, 150, 200, 255], "the color itself is fourth");
        assert!(p[0] > p[4] && p[4] > p[8] && p[8] > p[12] && p[12] > p[16] && p[16] > p[20]);
        assert_eq!(parse("#6496c8"), Some([100, 150, 200]));
    }
}
