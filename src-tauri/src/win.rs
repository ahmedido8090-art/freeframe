//! Thin safe wrappers over the Win32 calls Freeframe uses. Nothing here injects
//! code into, or reads memory of, another process.

use crate::geometry::Rect;
use std::collections::HashMap;
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd(id: isize) -> HWND {
    HWND(id as *mut _)
}

pub fn id(h: HWND) -> isize {
    h.0 as isize
}

fn wide_to_string(b: &[u16]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..end])
}

pub fn class_name(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn title(h: HWND) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}

/// pid -> lowercase exe name for every running process, without opening any of them.
pub fn processes() -> HashMap<u32, String> {
    let mut out = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            out.insert(e.th32ProcessID, wide_to_string(&e.szExeFile).to_lowercase());
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Full path of a process, using the most limited access right there is.
pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 520];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| String::from_utf16_lossy(&b[..n as usize]).to_lowercase())
    }
}

pub fn style(h: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 }
}

pub fn ex_style(h: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

pub fn set_ex_style(h: HWND, v: u32) {
    unsafe { SetWindowLongPtrW(h, GWL_EXSTYLE, v as isize) };
}

/// Takes the title bar off a frameless window of ours. The toolkit leaves the
/// style on, and once the window is no longer "layered" Windows can paint an
/// icon and minimize, maximize and close buttons over what it shows.
pub fn strip_title_bar(h: HWND) {
    let style = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
    let bare = style & !(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0);
    if style != bare {
        unsafe {
            SetWindowLongPtrW(h, GWL_STYLE, bare as isize);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
    }
}

fn cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut _ as *mut _, 4) }.is_ok() && v != 0
}

/// A normal application window that is safe to restyle or move.
pub fn is_app_window(h: HWND) -> bool {
    unsafe {
        if !IsWindow(Some(h)).as_bool() || !IsWindowVisible(h).as_bool() || cloaked(h) {
            return false;
        }
    }
    let ex = ex_style(h);
    if ex & WS_EX_TOOLWINDOW.0 != 0 || style(h) & WS_CHILD.0 != 0 {
        return false;
    }
    if style(h) & WS_CAPTION.0 != WS_CAPTION.0 && style(h) & WS_THICKFRAME.0 == 0 {
        return false;
    }
    !matches!(
        class_name(h).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow"
    )
}

/// App windows in front-to-back order.
pub fn app_windows() -> Vec<HWND> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let v = unsafe { &mut *(l.0 as *mut Vec<HWND>) };
        if is_app_window(h) {
            v.push(h);
        }
        true.into()
    }
    let mut v: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

pub fn minimized(h: HWND) -> bool {
    unsafe { IsIconic(h).as_bool() }
}

pub fn maximized(h: HWND) -> bool {
    unsafe { IsZoomed(h).as_bool() }
}

pub fn unmaximize(h: HWND) {
    unsafe {
        let _ = ShowWindowAsync(h, SW_RESTORE);
    }
}

pub fn toggle_maximize(h: HWND) {
    unsafe {
        let _ = ShowWindowAsync(h, if maximized(h) { SW_RESTORE } else { SW_MAXIMIZE });
    }
}

pub fn minimize(h: HWND) {
    unsafe {
        let _ = ShowWindowAsync(h, SW_MINIMIZE);
    }
}

pub fn close(h: HWND) {
    unsafe {
        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

fn from_rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

pub fn window_rect(h: HWND) -> Rect {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    from_rect(r)
}

/// The rectangle the user actually sees (without the invisible resize borders).
pub fn visible_rect(h: HWND) -> Rect {
    let mut r = RECT::default();
    let ok = unsafe {
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32)
    }
    .is_ok();
    if ok {
        from_rect(r)
    } else {
        window_rect(h)
    }
}

/// Converts a desired visible rectangle into the one SetWindowPos expects.
pub fn outer_for_visible(h: HWND, v: Rect) -> Rect {
    let (o, i) = (window_rect(h), visible_rect(h));
    Rect::new(v.x - (i.x - o.x), v.y - (i.y - o.y), v.w + (o.w - i.w), v.h + (o.h - i.h))
}

pub fn set_rect(h: HWND, r: Rect) {
    unsafe {
        let _ = SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

/// The window a dialog or popup belongs to; an ordinary window is its own.
pub fn root_owner(h: HWND) -> HWND {
    let root = unsafe { GetAncestor(h, GA_ROOTOWNER) };
    if root.0.is_null() {
        h
    } else {
        root
    }
}

/// Brings a window above the others without giving it the keyboard.
pub fn raise(h: HWND) {
    unsafe {
        let _ = SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

pub fn exists(h: HWND) -> bool {
    unsafe { IsWindow(Some(h)).as_bool() }
}

/// Where a minimized window will appear when it is restored.
pub fn set_restore_rect(h: HWND, r: Rect) {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe {
        if GetWindowPlacement(h, &mut p).is_ok() {
            p.rcNormalPosition = RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
            let _ = SetWindowPlacement(h, &p);
        }
    }
}

pub fn set_topmost(h: HWND, on: bool) {
    unsafe {
        let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

pub fn set_alpha(h: HWND, a: u8) {
    unsafe {
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA);
    }
}

pub fn alpha(h: HWND) -> Option<u8> {
    let mut a = 0u8;
    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
    unsafe { GetLayeredWindowAttributes(h, None, Some(&mut a), Some(&mut flags)) }.ok()?;
    (flags.0 & LWA_ALPHA.0 != 0).then_some(a)
}

pub fn dwm_set(h: HWND, attr: DWMWINDOWATTRIBUTE, v: u32) {
    unsafe {
        let _ = DwmSetWindowAttribute(h, attr, &v as *const _ as *const _, 4);
    }
}

pub fn work_area(m: HMONITOR) -> (Rect, Rect) {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(m, &mut mi);
    }
    (from_rect(mi.rcWork), from_rect(mi.rcMonitor))
}

pub fn monitor_of(h: HWND) -> HMONITOR {
    unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }
}

pub fn monitor_at(x: i32, y: i32) -> HMONITOR {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) }
}

pub fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        unsafe { &mut *(l.0 as *mut Vec<HMONITOR>) }.push(m);
        true.into()
    }
    let mut v: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

pub fn root_at(x: i32, y: i32) -> HWND {
    unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) }
}

pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn activate(h: HWND) {
    unsafe {
        let _ = SetForegroundWindow(h);
    }
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// True when the front window covers a whole monitor (games, videos, slideshows).
pub fn is_fullscreen(h: HWND) -> bool {
    if h.0.is_null() || matches!(class_name(h).as_str(), "Progman" | "WorkerW") {
        return false;
    }
    if style(h) & WS_CAPTION.0 == WS_CAPTION.0 {
        return false;
    }
    let (_, full) = work_area(monitor_of(h));
    let r = window_rect(h);
    r.x <= full.x && r.y <= full.y && r.right() >= full.right() && r.bottom() >= full.bottom()
}

/// Switches Windows' own minimize and maximize animation for one window.
pub fn set_transitions(h: HWND, on: bool) {
    let off = windows::core::BOOL::from(!on);
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as *const _, 4);
    }
}
