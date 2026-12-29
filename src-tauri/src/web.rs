//! The two small online lookups: weather (Open-Meteo, no account) and whether a
//! newer release exists on GitHub. Nothing is downloaded or run.

use crate::library::agent;
use serde::Serialize;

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

/// The release page of a newer version, if there is one.
pub fn check_update() -> Result<Option<Update>, String> {
    if REPOSITORY.is_empty() {
        return Err("No update source is set up in this build.".into());
    }
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
    let v = get_json(agent().get(&url))?;
    let tag = v["tag_name"].as_str().ok_or("no release published yet")?;
    Ok(newer(tag, env!("CARGO_PKG_VERSION")).then(|| Update {
        version: tag.to_string(),
        url: format!("https://github.com/{REPOSITORY}/releases/latest"),
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn compares_versions() {
        assert!(super::newer("v0.10.0", "0.9.1"));
        assert!(!super::newer("v0.2.0", "0.2.0"));
        assert!(!super::newer("v0.1.9", "0.2.0"));
    }
}
