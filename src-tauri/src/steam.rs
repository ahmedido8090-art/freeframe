//! Wallpaper Engine Workshop: searching with the user's own Steam Web API key,
//! and subscribing through the Steam client.
//!
//! The key is encrypted with Windows (DPAPI) for the current user, is never part
//! of the settings file or an export, is never handed back to the interface and
//! is only ever sent to api.steampowered.com.

use crate::library::Item;
use crate::{config, library};
use std::path::PathBuf;
use windows::core::{HSTRING, PCSTR};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const KEY_FILE: &str = "steam.key";

fn crypt(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if protect {
            CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        Some(bytes)
    }
}

fn read_key() -> Option<String> {
    let sealed = std::fs::read(config::dir().join(KEY_FILE)).ok()?;
    String::from_utf8(crypt(&sealed, false)?).ok()
}

pub fn has_key() -> bool {
    read_key().is_some()
}

pub fn forget_key() {
    let _ = std::fs::remove_file(config::dir().join(KEY_FILE));
}

pub fn valid_key(key: &str) -> bool {
    key.len() == 32 && key.chars().all(|c| c.is_ascii_hexdigit())
}

/// Tries the key against Steam and stores it only if it works.
pub fn save_key(key: &str) -> Result<(), String> {
    let key = key.trim();
    if !valid_key(key) {
        return Err("A Steam Web API key is 32 characters, digits 0-9 and letters A-F.".into());
    }
    query(key, "", "top", 1, "Video")?;
    let sealed = crypt(key.as_bytes(), true).ok_or("Windows could not encrypt the key")?;
    std::fs::write(config::dir().join(KEY_FILE), sealed).map_err(|e| e.to_string())
}

/// `tag` is "Video" (Freeframe plays it) or "Scene" (handed to Wallpaper Engine).
fn query(key: &str, search: &str, sort: &str, page: u32, tag: &str) -> Result<Vec<Item>, String> {
    let tag = if tag == "Scene" { "Scene" } else { "Video" };
    let kind = match () {
        _ if !search.trim().is_empty() => "12",
        _ if sort == "new" => "1",
        _ if sort == "popular" => "9",
        _ if sort == "trend" => "3",
        _ => "0",
    };
    let page = page.max(1).to_string();
    let response = library::agent()
        .get("https://api.steampowered.com/IPublishedFileService/QueryFiles/v1/")
        .query("key", key)
        .query("appid", "431960")
        .query("query_type", kind)
        .query("days", "30")
        .query("page", &page)
        .query("numperpage", "30")
        .query("search_text", search)
        .query("requiredtags[0]", tag)
        .query("requiredtags[1]", "Everyone")
        .query("return_previews", "true")
        .call();
    // never pass the library's error text on: it can contain the address, and so the key
    let mut response = response.map_err(|e| match e {
        ureq::Error::StatusCode(401 | 403) => "Steam rejected the key.".to_string(),
        ureq::Error::StatusCode(429) => "Steam says too many requests. Try again later.".to_string(),
        ureq::Error::StatusCode(c) => format!("Steam answered with error {c}."),
        _ => "Steam could not be reached.".to_string(),
    })?;
    let text = response.body_mut().read_to_string().map_err(|_| "Steam's answer was cut off.".to_string())?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|_| "Unexpected answer from Steam.".to_string())?;
    Ok(parse(&v, if tag == "Scene" { "engine" } else { "video" }))
}

fn parse(v: &serde_json::Value, shown_by: &str) -> Vec<Item> {
    let s = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    v["response"]["publishedfiledetails"]
        .as_array()
        .map(|all| {
            all.iter()
                .map(|w| Item {
                    id: s(&w["publishedfileid"]),
                    name: s(&w["title"]),
                    kind: shown_by.into(),
                    source: "workshop".into(),
                    path: s(&w["publishedfileid"]),
                    thumb: s(&w["preview_url"]),
                    colors: vec![],
                })
                .filter(|i| !i.id.is_empty() && i.id.chars().all(|c| c.is_ascii_digit()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn search(text: &str, sort: &str, page: u32, tag: &str) -> Result<Vec<Item>, String> {
    let key = read_key().ok_or("Add your Steam API key first.")?;
    query(&key, text, sort, page, tag)
}

/// Steam's library that ships inside the user's own Wallpaper Engine.
pub fn engine_dll() -> Option<PathBuf> {
    library::steam_libraries()
        .into_iter()
        .map(|root| root.join("steamapps/common/wallpaper_engine/bin/steam_api64.dll"))
        .find(|p| p.exists())
}

fn engine_exe() -> Option<PathBuf> {
    Some(engine_dll()?.parent()?.parent()?.join("wallpaper64.exe")).filter(|p| p.exists())
}

/// Whether Wallpaper Engine has a window on the desktop, which is the only sure
/// sign that a request to show something worked.
pub fn engine_drawing() -> bool {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, EnumWindows, IsWindowVisible};

    unsafe extern "system" fn child(h: HWND, found: LPARAM) -> BOOL {
        let (names, hit) = unsafe { &mut *(found.0 as *mut (std::collections::HashMap<u32, String>, bool)) };
        let ours = names.get(&crate::win::pid(h)).is_some_and(|n| {
            let n = n.to_ascii_lowercase();
            n.starts_with("wallpaper") || n.starts_with("webwallpaper")
        });
        *hit |= ours && unsafe { IsWindowVisible(h) }.as_bool();
        (!*hit).into()
    }
    // wallpapers live inside the desktop: under Progman or one of the WorkerW windows
    unsafe extern "system" fn top(h: HWND, found: LPARAM) -> BOOL {
        if matches!(crate::win::class_name(h).as_str(), "Progman" | "WorkerW") {
            let _ = unsafe { EnumChildWindows(Some(h), Some(child), found) };
        }
        true.into()
    }
    let mut found = (crate::win::processes(), false);
    let _ = unsafe { EnumWindows(Some(top), LPARAM(&mut found as *mut _ as isize)) };
    found.1
}

fn tray_running() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    unsafe { FindWindowW(windows::core::w!("WPETrayWindow"), None) }.is_ok()
}

fn wait_for(seconds: u64, ready: impl Fn() -> bool) -> bool {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while !ready() {
        if std::time::Instant::now() > until {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    true
}

/// Has Wallpaper Engine show a scene or web item, using its command line, and
/// starts it first when it is not running. Blocks until it is drawing.
pub fn show_in_engine(project: &std::path::Path) -> Result<(), String> {
    if !library::is_project(project) {
        return Err("Not a Workshop item.".into());
    }
    let exe = engine_exe().ok_or("Wallpaper Engine is not installed.")?;
    let pause = |s| std::thread::sleep(std::time::Duration::from_secs(s));
    let send = || -> Result<(), String> {
        let run = |args: &[&std::ffi::OsStr]| std::process::Command::new(&exe).args(args).spawn().map_err(|e| e.to_string());
        run(&["-control".as_ref(), "openWallpaper".as_ref(), "-file".as_ref(), project.as_os_str()])?;
        // in case it was stopped or paused
        run(&["-control".as_ref(), "play".as_ref()])?;
        Ok(())
    };
    if !tray_running() {
        std::process::Command::new(&exe).spawn().map_err(|e| e.to_string())?;
        wait_for(20, tray_running);
        pause(2);
    }
    send()?;
    if wait_for(6, engine_drawing) {
        return Ok(());
    }
    // running but not drawing, as in its safe mode: start it the way Steam does
    crate::keys::open("steam://rungameid/431960");
    pause(6);
    send()?;
    if wait_for(12, engine_drawing) {
        return Ok(());
    }
    Err("Wallpaper Engine did not start drawing. Open it from Steam, then pick the wallpaper again.".into())
}

/// Stops Wallpaper Engine drawing, if it is running, so ours can be seen.
pub fn stop_engine() {
    // its background service always runs, so "is it running" tells us nothing
    if let Some(exe) = engine_exe() {
        let _ = std::process::Command::new(exe).args(["-control", "stop"]).spawn();
    }
}

/// Asks Steam to (un)subscribe. Runs in a short-lived copy of Freeframe so the
/// Steam library is never loaded into the app itself.
pub fn set_subscribed(id: u64, on: bool) -> Result<(), String> {
    if engine_dll().is_none() {
        return Err("Wallpaper Engine is not installed.".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let status = std::process::Command::new(exe)
        .args(["--steam", if on { "subscribe" } else { "unsubscribe" }, &id.to_string()])
        .status()
        .map_err(|e| e.to_string())?;
    match status.code() {
        Some(0) => Ok(()),
        Some(2) => Err("Steam is not running, or this account does not own Wallpaper Engine.".into()),
        _ => Err("Steam did not accept the request. Use \"Open in Steam\" instead.".into()),
    }
}

/// The functions of steam_api64.dll that are needed, looked up by name.
struct Api {
    init_flat: Option<unsafe extern "C" fn(*mut [u8; 1024]) -> i32>,
    init: Option<unsafe extern "C" fn() -> bool>,
    ugc: unsafe extern "C" fn() -> *mut core::ffi::c_void,
    subscribe: unsafe extern "C" fn(*mut core::ffi::c_void, u64) -> u64,
    unsubscribe: unsafe extern "C" fn(*mut core::ffi::c_void, u64) -> u64,
    download: unsafe extern "C" fn(*mut core::ffi::c_void, u64, bool) -> bool,
    run: unsafe extern "C" fn(),
    shutdown: unsafe extern "C" fn(),
}

// each pointer's type is the one declared on the field it goes into
#[allow(clippy::missing_transmute_annotations)]
unsafe fn load(dll: &std::path::Path) -> Option<Api> {
    unsafe {
        let module = LoadLibraryW(&HSTRING::from(dll.as_os_str())).ok()?;
        let find = |name: &str| GetProcAddress(module, PCSTR(format!("{name}\0").as_ptr()));
        macro_rules! f {
            ($name:expr) => {
                std::mem::transmute(find($name)?)
            };
        }
        // the interface version differs between releases of the library
        let ugc = (14..=30).rev().find_map(|v| find(&format!("SteamAPI_SteamUGC_v{v:03}")))?;
        Some(Api {
            init_flat: find("SteamAPI_InitFlat").map(|p| std::mem::transmute(p)),
            init: find("SteamAPI_Init").or_else(|| find("SteamAPI_InitSafe")).map(|p| std::mem::transmute(p)),
            ugc: std::mem::transmute(ugc),
            subscribe: f!("SteamAPI_ISteamUGC_SubscribeItem"),
            unsubscribe: f!("SteamAPI_ISteamUGC_UnsubscribeItem"),
            download: f!("SteamAPI_ISteamUGC_DownloadItem"),
            run: f!("SteamAPI_RunCallbacks"),
            shutdown: f!("SteamAPI_Shutdown"),
        })
    }
}

/// True if the installed library offers everything needed. Does not contact Steam.
pub fn library_usable() -> bool {
    engine_dll().is_some_and(|d| unsafe { load(&d) }.is_some_and(|a| a.init.is_some() || a.init_flat.is_some()))
}

/// Entry point of the helper process. Exit code 0 ok, 2 Steam unavailable, 1 other.
pub fn helper(action: &str, id: &str) -> i32 {
    let Ok(id) = id.parse::<u64>() else { return 1 };
    let Some(api) = engine_dll().and_then(|d| unsafe { load(&d) }) else { return 1 };
    std::env::set_var("SteamAppId", "431960");
    std::env::set_var("SteamGameId", "431960");
    unsafe {
        let started = match (api.init_flat, api.init) {
            (Some(f), _) => f(&mut [0; 1024]) == 0,
            (None, Some(f)) => f(),
            _ => false,
        };
        if !started {
            return 2;
        }
        let ugc = (api.ugc)();
        if ugc.is_null() {
            (api.shutdown)();
            return 1;
        }
        let call = if action == "unsubscribe" { (api.unsubscribe)(ugc, id) } else { (api.subscribe)(ugc, id) };
        if action == "subscribe" {
            (api.download)(ugc, id, true);
        }
        // give the client a moment to take the request before we disconnect
        for _ in 0..30 {
            (api.run)();
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        (api.shutdown)();
        i32::from(call == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_format() {
        assert!(valid_key("0123456789ABCDEF0123456789abcdef"));
        assert!(!valid_key("0123"));
        assert!(!valid_key("0123456789ABCDEF0123456789abcde&"));
    }

    #[test]
    fn encrypts_and_decrypts_for_this_user() {
        let sealed = crypt(b"secret", true).unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"secret"));
        assert_eq!(crypt(&sealed, false).unwrap(), b"secret");
    }

    #[test]
    fn reads_workshop_results() {
        let v = serde_json::json!({"response":{"publishedfiledetails":[
            {"publishedfileid":"123","title":"A","preview_url":"https://x"}, {"publishedfileid":"../x"}]}});
        let items = parse(&v, "video");
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].id.as_str(), items[0].source.as_str()), ("123", "workshop"));
    }
}
