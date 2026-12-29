//! Picture-in-picture: a small always-on-top window into which Windows draws a
//! live copy of another window. No injection and no screen capture.
//!
//! Drag to move, wheel to resize, Ctrl+wheel to fade, Shift+drag to crop,
//! double-click to undo the crop, click to go to the window, right-click to close.

use crate::win;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::channel;
use std::sync::OnceLock;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TOGGLE: u32 = WM_APP + 1;
const WM_CLOSE_ALL: u32 = WM_APP + 2;
const START_WIDTH: i32 = 360;

static THREAD: OnceLock<u32> = OnceLock::new();

#[derive(Clone, Copy)]
enum Drag {
    Move { grab: POINT },
    Crop { from: POINT, to: POINT },
}

struct Pip {
    source: isize,
    thumb: isize,
    /// the part of the source being shown, in its own pixels
    crop: Option<RECT>,
    opacity: u8,
    drag: Option<Drag>,
    moved: bool,
}

thread_local! {
    static PIPS: RefCell<HashMap<isize, Pip>> = RefCell::new(HashMap::new());
}

fn thread() -> u32 {
    *THREAD.get_or_init(|| {
        let (ready, id) = channel();
        std::thread::spawn(move || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // creates the queue
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: GetModuleHandleW(None).map(Into::into).unwrap_or_default(),
                lpszClassName: w!("FreeframePip"),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: CreateSolidBrush(COLORREF(0x001b1e20)),
                style: CS_DBLCLKS,
                ..Default::default()
            };
            RegisterClassW(&class);
            let _ = ready.send(GetCurrentThreadId());
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                match msg.message {
                    WM_TOGGLE if msg.hwnd.0.is_null() => toggle_here(msg.wParam.0 as isize),
                    WM_CLOSE_ALL if msg.hwnd.0.is_null() => {
                        for h in PIPS.with(|p| p.borrow().keys().copied().collect::<Vec<_>>()) {
                            let _ = DestroyWindow(win::hwnd(h));
                        }
                    }
                    _ => {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        });
        id.recv().unwrap_or(0)
    })
}

/// Shows a copy of the window, or removes the one it already has.
pub fn toggle(source: isize) {
    let _ = unsafe { PostThreadMessageW(thread(), WM_TOGGLE, WPARAM(source as usize), LPARAM(0)) };
}

pub fn close_all() {
    if let Some(&id) = THREAD.get() {
        let _ = unsafe { PostThreadMessageW(id, WM_CLOSE_ALL, WPARAM(0), LPARAM(0)) };
    }
}

/// The inside of the source window, without its title bar and border.
fn inside(p: &Pip) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(win::hwnd(p.source), &mut r) };
    if r.right > 0 && r.bottom > 0 {
        return (r.right, r.bottom);
    }
    unsafe { DwmQueryThumbnailSourceSize(p.thumb) }.map(|s| (s.cx, s.cy)).unwrap_or((16, 9))
}

fn source_size(p: &Pip) -> (i32, i32) {
    match p.crop {
        Some(r) => (r.right - r.left, r.bottom - r.top),
        None => inside(p),
    }
}

/// Tells Windows what to draw where.
fn draw(h: HWND, p: &Pip) {
    let mut client = RECT::default();
    let _ = unsafe { GetClientRect(h, &mut client) };
    let selecting = matches!(p.drag, Some(Drag::Crop { .. }));
    let mut props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
        fSourceClientAreaOnly: true.into(),
        rcDestination: client,
        // dimmed while choosing a crop, so the outline drawn underneath shows
        opacity: if selecting { 140 } else { 255 },
        fVisible: true.into(),
        ..Default::default()
    };
    let (w, hh) = inside(p);
    props.dwFlags |= DWM_TNP_RECTSOURCE;
    props.rcSource = p.crop.unwrap_or(RECT { left: 0, top: 0, right: w, bottom: hh });
    let _ = unsafe { DwmUpdateThumbnailProperties(p.thumb, &props) };
}

/// Resizes the window to `width`, keeping the shape of what it shows.
fn fit(h: HWND, p: &Pip, width: i32) {
    let (sw, sh) = source_size(p);
    let width = width.clamp(160, 1600);
    let height = (width as i64 * sh.max(1) as i64 / sw.max(1) as i64).clamp(60, 1200) as i32;
    let _ = unsafe { SetWindowPos(h, None, 0, 0, width, height, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
    draw(h, p);
}

fn toggle_here(source: isize) {
    let existing = PIPS.with(|p| p.borrow().iter().find(|(_, pip)| pip.source == source).map(|(&h, _)| h));
    if let Some(h) = existing {
        let _ = unsafe { DestroyWindow(win::hwnd(h)) };
        return;
    }
    let (area, _) = win::work_area(win::monitor_of(win::hwnd(source)));
    let count = PIPS.with(|p| p.borrow().len()) as i32;
    let (x, y) = (area.right() - START_WIDTH - 20, area.bottom() - 230 - count * 220);
    unsafe {
        let Ok(h) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            w!("FreeframePip"), w!("Freeframe picture in picture"), WS_POPUP,
            x, y.max(area.y + 20), START_WIDTH, 204, None, None, None, None,
        ) else {
            return;
        };
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        win::dwm_set(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
        let Ok(thumb) = DwmRegisterThumbnail(h, win::hwnd(source)) else {
            let _ = DestroyWindow(h);
            return;
        };
        let pip = Pip { source, thumb, crop: None, opacity: 255, drag: None, moved: false };
        fit(h, &pip, START_WIDTH);
        PIPS.with(|p| p.borrow_mut().insert(win::id(h), pip));
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        SetTimer(Some(h), 1, 700, None);
    }
}

fn point(l: LPARAM) -> POINT {
    POINT { x: (l.0 & 0xffff) as i16 as i32, y: ((l.0 >> 16) & 0xffff) as i16 as i32 }
}

/// Turns a rectangle drawn on the copy into the matching part of the source.
pub fn crop_of(shown: RECT, client: (i32, i32), a: (i32, i32), b: (i32, i32)) -> Option<RECT> {
    let (cw, ch) = client;
    let (x0, x1) = (a.0.min(b.0).clamp(0, cw), a.0.max(b.0).clamp(0, cw));
    let (y0, y1) = (a.1.min(b.1).clamp(0, ch), a.1.max(b.1).clamp(0, ch));
    if cw <= 0 || ch <= 0 || x1 - x0 < 24 || y1 - y0 < 24 {
        return None;
    }
    let (sw, sh) = (shown.right - shown.left, shown.bottom - shown.top);
    Some(RECT {
        left: shown.left + x0 * sw / cw,
        top: shown.top + y0 * sh / ch,
        right: shown.left + x1 * sw / cw,
        bottom: shown.top + y1 * sh / ch,
    })
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let id = win::id(h);
    // taken out while handled, because window calls can re-enter this function
    let Some(mut p) = PIPS.with(|m| m.borrow_mut().remove(&id)) else {
        return unsafe { DefWindowProcW(h, msg, wp, lp) };
    };
    let mut keep = true;
    let mut handled = true;
    unsafe {
        match msg {
            WM_LBUTTONDOWN => {
                let at = point(lp);
                SetCapture(h);
                p.moved = false;
                p.drag = Some(if GetKeyState(VK_SHIFT.0 as i32) < 0 { Drag::Crop { from: at, to: at } } else { Drag::Move { grab: at } });
                draw(h, &p);
            }
            WM_MOUSEMOVE => match p.drag {
                Some(Drag::Move { grab }) => {
                    let at = point(lp);
                    if p.moved || (at.x - grab.x).abs() + (at.y - grab.y).abs() > 4 {
                        p.moved = true;
                        let r = win::window_rect(h);
                        let _ = SetWindowPos(h, None, r.x + at.x - grab.x, r.y + at.y - grab.y, 0, 0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                }
                Some(Drag::Crop { from, .. }) => {
                    p.drag = Some(Drag::Crop { from, to: point(lp) });
                    let _ = InvalidateRect(Some(h), None, true);
                }
                None => {}
            },
            WM_LBUTTONUP => {
                let drag = p.drag.take();
                let _ = ReleaseCapture();
                match drag {
                    Some(Drag::Move { .. }) if !p.moved => {
                        let source = win::hwnd(p.source);
                        if win::minimized(source) {
                            let _ = ShowWindow(source, SW_RESTORE);
                        }
                        win::activate(source);
                    }
                    Some(Drag::Crop { from, to }) => {
                        let mut client = RECT::default();
                        let _ = GetClientRect(h, &mut client);
                        let size = inside(&p);
                        let shown = p.crop.unwrap_or(RECT { left: 0, top: 0, right: size.0, bottom: size.1 });
                        if let Some(part) = crop_of(shown, (client.right, client.bottom), (from.x, from.y), (to.x, to.y)) {
                            p.crop = Some(part);
                            fit(h, &p, win::window_rect(h).w);
                        }
                        let _ = InvalidateRect(Some(h), None, true);
                    }
                    _ => {}
                }
                draw(h, &p);
            }
            WM_LBUTTONDBLCLK => {
                p.crop = None;
                fit(h, &p, win::window_rect(h).w);
            }
            WM_MOUSEWHEEL => {
                let up = (wp.0 >> 16) as i16 > 0;
                if GetKeyState(VK_CONTROL.0 as i32) < 0 {
                    p.opacity = (p.opacity as i32 + if up { 20 } else { -20 }).clamp(60, 255) as u8;
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), p.opacity, LWA_ALPHA);
                } else {
                    let width = win::window_rect(h).w;
                    fit(h, &p, if up { width * 11 / 10 } else { width * 10 / 11 });
                }
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                if let Some(Drag::Crop { from, to }) = p.drag {
                    let r = RECT { left: from.x.min(to.x), top: from.y.min(to.y), right: from.x.max(to.x), bottom: from.y.max(to.y) };
                    let brush = CreateSolidBrush(COLORREF(0x004c70d0));
                    FillRect(dc, &r, brush);
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(h, &ps);
            }
            // gone when the window it copies is gone
            WM_TIMER => {
                if !IsWindow(Some(win::hwnd(p.source))).as_bool() {
                    keep = false;
                } else {
                    draw(h, &p);
                }
            }
            WM_RBUTTONUP | WM_CLOSE => keep = false,
            WM_DESTROY => {
                let _ = DwmUnregisterThumbnail(p.thumb);
                return LRESULT(0);
            }
            _ => handled = false,
        }
    }
    PIPS.with(|m| m.borrow_mut().insert(id, p));
    if !keep {
        let _ = unsafe { DestroyWindow(h) };
    }
    if handled {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(h, msg, wp, lp) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_maps_onto_the_source() {
        let whole = RECT { left: 0, top: 0, right: 1600, bottom: 900 };
        let part = crop_of(whole, (320, 180), (160, 90), (320, 180)).unwrap();
        assert_eq!((part.left, part.top, part.right, part.bottom), (800, 450, 1600, 900));
        // cropping a crop stays inside it
        let again = crop_of(part, (320, 180), (0, 0), (160, 90)).unwrap();
        assert_eq!((again.left, again.right), (800, 1200));
        assert!(crop_of(whole, (320, 180), (10, 10), (20, 20)).is_none(), "a tiny box is a slip");
    }
}
