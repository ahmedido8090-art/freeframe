//! Weather (Open-Meteo, no account) and updates from this project's GitHub
//! releases. An installer is only downloaded when the user asks for it.

use crate::library::agent;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

/// "owner/name" of the GitHub repository releases are published to.
pub const REPOSITORY: &str = "ahmedido8090-art/freeframe";

fn get_json(request: ureq::RequestBuilder<ureq::typestate::WithoutBody>) -> Result<serde_json::Value, String> {
    let mut response = request.call().map_err(|e| e.to_string())?;
    let text = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// Only the city name typed by the user is sent.
pub fn find_city(name: &str) -> Result<Vec<Place>, String> {
    let v = get_json(agent().get("https://geocoding-api.open-meteo.com/v1/search").query("name", name).query("count", "5"))?;
    Ok(v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let country = r["country"].as_str().unwrap_or("");
            Some(Place {
                name: format!("{}, {country}", r["name"].as_str()?),
                lat: r["latitude"].as_f64()?,
                lon: r["longitude"].as_f64()?,
            })
        })
        .collect())
}

/// Current conditions and three days, as Open-Meteo returns them.
pub fn weather(lat: f64, lon: f64, fahrenheit: bool) -> Result<serde_json::Value, String> {
    get_json(
        agent()
            .get("https://api.open-meteo.com/v1/forecast")
            .query("latitude", lat.to_string())
            .query("longitude", lon.to_string())
            .query("current", "temperature_2m,weather_code")
            .query("daily", "weather_code,temperature_2m_max,temperature_2m_min")
            .query("forecast_days", "4")
            .query("timezone", "auto")
            .query("temperature_unit", if fahrenheit { "fahrenheit" } else { "celsius" }),
    )
}

fn numbers(v: &str) -> Vec<u32> {
    v.trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn newer(latest: &str, current: &str) -> bool {
    numbers(latest) > numbers(current)
}

#[derive(Serialize)]
pub struct Update {
    pub version: String,
    pub url: String,
}

fn latest_release() -> Result<serde_json::Value, String> {
    if REPOSITORY.is_empty() {
        return Err("No update source is set up in this build.".into());
    }
    get_json(agent().get(&format!("https://api.github.com/repos/{REPOSITORY}/releases/latest")))
}

/// The installer in a release: where it is and what its SHA-256 must be. Only
/// files from this repository's releases, with a published hash, qualify.
fn installer_of(release: &serde_json::Value) -> Option<(String, String)> {
    let ours = format!("https://github.com/{REPOSITORY}/releases/download/");
    release["assets"].as_array()?.iter().find_map(|a| {
        let url = a["browser_download_url"].as_str()?;
        let hash = a["digest"].as_str()?.strip_prefix("sha256:")?;
        (url.starts_with(&ours) && url.ends_with("-setup.exe")).then(|| (url.to_string(), hash.to_ascii_lowercase()))
    })
}

fn matches_hash(data: &[u8], expected: &str) -> bool {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect::<String>() == expected
}

/// Downloads the newest installer and returns it only if it arrived intact.
pub fn download_installer() -> Result<PathBuf, String> {
    let (url, hash) = installer_of(&latest_release()?).ok_or("that release has no installer to download")?;
    let mut response = agent().get(&url).call().map_err(|e| e.to_string())?;
    let data = response.body_mut().with_config().limit(100 << 20).read_to_vec().map_err(|e| e.to_string())?;
    if !matches_hash(&data, &hash) {
        return Err("the download does not match the published file, so it was not run".into());
    }
    let folder = std::env::temp_dir().join("Freeframe-update");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join("Freeframe-setup.exe");
    std::fs::write(&path, data).map_err(|e| e.to_string())?;
    Ok(path)
}

/// A newer version, if there is one.
pub fn check_update() -> Result<Option<Update>, String> {
    let v = latest_release()?;
    let tag = v["tag_name"].as_str().ok_or("no release published yet")?;
    Ok(newer(tag, env!("CARGO_PKG_VERSION")).then(|| Update {
        version: tag.to_string(),
        url: format!("https://github.com/{REPOSITORY}/releases/latest"),
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_takes_a_hashed_installer_from_our_releases() {
        let asset = |url: &str, digest: &str| serde_json::json!({ "assets": [{ "browser_download_url": url, "digest": digest }] });
        let ours = format!("https://github.com/{}/releases/download/v9/Freeframe_9_x64-setup.exe", super::REPOSITORY);
        assert!(super::installer_of(&asset(&ours, "sha256:AB")).is_some_and(|a| a.1 == "ab"));
        assert!(super::installer_of(&asset(&ours, "")).is_none());
        assert!(super::installer_of(&asset("https://example.com/x-setup.exe", "sha256:ab")).is_none());
        assert!(super::matches_hash(b"abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
        assert!(!super::matches_hash(b"abd", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    }

    /// Needs the network: downloads and verifies the real installer, without running it.
    #[test]
    #[ignore]
    fn downloads_the_published_installer() {
        let path = super::download_installer().unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > 1_000_000);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn compares_versions() {
        assert!(super::newer("v0.10.0", "0.9.1"));
        assert!(!super::newer("v0.2.0", "0.2.0"));
        assert!(!super::newer("v0.1.9", "0.2.0"));
    }
}
