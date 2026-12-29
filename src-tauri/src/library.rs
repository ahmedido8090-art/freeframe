//! Wallpapers from disk (your folder, downloads, installed Wallpaper Engine
//! items) and from Wallhaven's public, safe-for-work search.

use crate::config;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use windows::core::w;
use windows::Win32::System::Registry::*;

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub name: String,
    /// "image", "video", or "engine" for items only Wallpaper Engine can draw
    pub kind: String,
    /// "local", "engine" or "wallhaven"
    pub source: String,
    /// local file, or the download address for Wallhaven
    pub path: String,
    pub thumb: String,
    pub colors: Vec<String>,
}

pub fn kind_of(p: &Path) -> Option<&'static str> {
    match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => Some("image"),
        "mp4" | "webm" | "mkv" | "mov" => Some("video"),
        _ => None,
    }
}

fn local(path: PathBuf, source: &str, name: Option<String>, thumb: Option<PathBuf>) -> Option<Item> {
    let kind = kind_of(&path)?;
    let text = path.display().to_string();
    Some(Item {
        id: text.clone(),
        name: name.unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned()),
        kind: kind.into(),
        source: source.into(),
        thumb: thumb.map(|t| t.display().to_string()).unwrap_or_default(),
        path: text,
        colors: vec![],
    })
}

/// Media files in a folder and one level below it.
fn scan(dir: &Path, out: &mut Vec<Item>, depth: u8) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        if out.len() >= 400 {
            return;
        }
        let p = e.path();
        if p.is_dir() && depth > 0 {
            scan(&p, out, depth - 1);
        } else {
            out.extend(local(p, "local", None, None));
        }
    }
}

pub fn downloads_dir() -> PathBuf {
    let d = config::dir().join("library");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn steam_dir() -> Option<PathBuf> {
    let mut buf = [0u16; 520];
    let mut len = (buf.len() * 2) as u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Valve\\Steam"), w!("SteamPath"), RRF_RT_REG_SZ, None,
            Some(buf.as_mut_ptr() as *mut _), Some(&mut len))
    }
    .ok()
    .ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)])))
}

/// Library roots listed in Steam's libraryfolders.vdf.
pub fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|l| l.trim().strip_prefix("\"path\""))
        .map(|v| PathBuf::from(v.trim().trim_matches('"').replace("\\\\", "\\")))
        .collect()
}

/// Every Steam library folder on this PC.
pub fn steam_libraries() -> Vec<PathBuf> {
    let Some(steam) = steam_dir() else { return vec![] };
    let vdf = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    library_paths(&vdf)
}

/// Copies pictures and videos the user picked into Freeframe's own library.
pub fn add(files: &[PathBuf]) {
    for f in files {
        if let (Some(_), Some(name)) = (kind_of(f), f.file_name()) {
            let target = downloads_dir().join(name);
            if !target.exists() {
                let _ = std::fs::copy(f, target);
            }
        }
    }
}

/// Items the user already has from the Workshop.
fn engine_items(out: &mut Vec<Item>) {
    for root in steam_libraries() {
        let Ok(items) = std::fs::read_dir(root.join("steamapps/workshop/content/431960")) else { continue };
        for dir in items.flatten().map(|e| e.path()) {
            let Ok(text) = std::fs::read_to_string(dir.join("project.json")) else { continue };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
            // only plain file names, so a downloaded item cannot point elsewhere
            let inside = |key: &str| {
                let name = v[key].as_str()?;
                let p = Path::new(name);
                (p.file_name()? == p.as_os_str()).then(|| dir.join(p))
            };
            let title = v["title"].as_str().map(str::to_string);
            let thumb = inside("preview");
            let kind = v["type"].as_str().unwrap_or("").to_ascii_lowercase();
            if kind == "scene" || kind == "web" {
                let project = dir.join("project.json").display().to_string();
                out.push(Item {
                    id: project.clone(),
                    name: title.unwrap_or_else(|| "Wallpaper Engine item".into()),
                    kind: "engine".into(),
                    source: "engine".into(),
                    path: project,
                    thumb: thumb.map(|t| t.display().to_string()).unwrap_or_default(),
                    colors: vec![],
                });
            } else if let Some(file) = inside("file") {
                out.extend(local(file, "engine", title, thumb));
            }
        }
    }
}

/// True only for a project.json inside a Steam Workshop folder for Wallpaper Engine.
pub fn is_project(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == "project.json")
        && steam_libraries().iter().any(|root| {
            path.parent().and_then(Path::parent) == Some(&root.join("steamapps/workshop/content/431960"))
        })
}

pub fn list(folder: &str) -> Vec<Item> {
    let mut out = vec![];
    scan(&downloads_dir(), &mut out, 0);
    if !folder.is_empty() {
        scan(Path::new(folder), &mut out, 1);
    }
    engine_items(&mut out);
    out
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .user_agent("wallpaper-client")
        .build()
        .into()
}

/// Only the search words and page number leave the computer.
pub fn wallhaven(query: &str, sort: &str, page: u32) -> Result<Vec<Item>, String> {
    let sort = if ["toplist", "hot", "date_added", "random", "relevance"].contains(&sort) { sort } else { "toplist" };
    let mut response = agent()
        .get("https://wallhaven.cc/api/v1/search")
        .query("q", query)
        .query("sorting", sort)
        .query("page", page.max(1).to_string())
        .query("purity", "100")
        .query("atleast", "1920x1080")
        .call()
        .map_err(|e| e.to_string())?;
    let text = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let s = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    Ok(v["data"]
        .as_array()
        .ok_or("unexpected answer from Wallhaven")?
        .iter()
        .map(|w| Item {
            id: s(&w["id"]),
            name: format!("{} · {}", s(&w["id"]), s(&w["resolution"])),
            kind: "image".into(),
            source: "wallhaven".into(),
            path: s(&w["path"]),
            thumb: s(&w["thumbs"]["small"]),
            colors: w["colors"].as_array().map(|c| c.iter().map(s).collect()).unwrap_or_default(),
        })
        .collect())
}

/// File name for a Wallhaven picture, only if the address is really theirs.
pub fn download_name(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://w.wallhaven.cc/full/")?;
    let name = rest.rsplit('/').next()?;
    let ok = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') && !name.starts_with('.');
    (ok && kind_of(Path::new(name)) == Some("image")).then_some(name)
}

pub fn download(url: &str) -> Result<PathBuf, String> {
    let target = downloads_dir().join(download_name(url).ok_or("not a Wallhaven picture")?);
    if !target.exists() {
        let mut response = agent().get(url).call().map_err(|e| e.to_string())?;
        let mut bytes = vec![];
        response.body_mut().as_reader().take(60 << 20).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        std::fs::write(&target, bytes).map_err(|e| e.to_string())?;
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_wallhaven_pictures() {
        assert_eq!(download_name("https://w.wallhaven.cc/full/ab/wallhaven-abc123.jpg"), Some("wallhaven-abc123.jpg"));
        assert_eq!(download_name("https://w.wallhaven.cc/full/ab/x.exe"), None);
        assert_eq!(download_name("https://evil.test/full/a.jpg"), None);
        assert_eq!(download_name("https://w.wallhaven.cc/full/..%5c..%5ca.jpg"), None);
    }

    #[test]
    fn reads_steam_libraries() {
        let vdf = "\t\t\"path\"\t\t\"D:\\\\Games\\\\Steam\"\n\t\t\"label\"\t\"\"";
        assert_eq!(library_paths(vdf), vec![PathBuf::from("D:\\Games\\Steam")]);
    }
}
