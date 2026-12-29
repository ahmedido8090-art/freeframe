//! Short sounds for window actions. The three packs are generated here from
//! simple maths, so there are no sound files and nothing to license.

use crate::config::Sounds;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_MEMORY, SND_NODEFAULT};

pub const KINDS: [&str; 5] = ["snap", "maximize", "minimize", "close", "swipe"];
const RATE: f32 = 22050.0;

/// One sound as samples between -1 and 1.
fn samples(pack: &str, kind: &str) -> Vec<f32> {
    // higher for opening up, lower for putting away
    let pitch = match kind {
        "maximize" => 1.25,
        "minimize" => 0.75,
        "close" => 0.6,
        "swipe" => 1.0,
        _ => 1.1,
    };
    let seconds = match pack {
        "glass" => 0.28,
        "wood" => 0.11,
        _ => 0.14,
    };
    let mut seed = 0x2545_f491u32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed as f32 / u32::MAX as f32) * 2.0 - 1.0
    };
    let mut smooth = 0.0f32;
    (0..(seconds * RATE) as usize)
        .map(|i| {
            let t = i as f32 / RATE;
            let fade_in = (t / 0.003).min(1.0);
            let sine = |f: f32| (std::f32::consts::TAU * f * t).sin();
            fade_in
                * match pack {
                    // a chime: a note and its bright, faster-fading overtone
                    "glass" => {
                        let f = 880.0 * pitch;
                        sine(f) * (-t * 16.0).exp() * 0.6 + sine(f * 2.76) * (-t * 30.0).exp() * 0.25
                    }
                    // a knock: low and gone at once
                    "wood" => {
                        let f = 220.0 * pitch;
                        sine(f) * (-t * 55.0).exp() * 0.8 + sine(f * 3.9) * (-t * 130.0).exp() * 0.25
                    }
                    // a rustle: softened noise
                    _ => {
                        smooth += (noise() - smooth) * (0.18 * pitch).min(1.0);
                        smooth * (-t * 32.0).exp() * 1.3
                    }
                }
        })
        .collect()
}

/// A complete 16-bit mono WAV file.
pub fn wav(pack: &str, kind: &str, volume: u32) -> Vec<u8> {
    let data: Vec<u8> = samples(pack, kind)
        .into_iter()
        .flat_map(|s| ((s * volume.min(100) as f32 / 100.0).clamp(-1.0, 1.0) * 30000.0).round().to_bytes_i16())
        .collect();
    let rate = RATE as u32;
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for v in [16u32, 0x0001_0001, rate, rate * 2, 0x0010_0002] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

trait ToI16 {
    fn to_bytes_i16(self) -> [u8; 2];
}
impl ToI16 for f32 {
    fn to_bytes_i16(self) -> [u8; 2] {
        (self as i16).to_le_bytes()
    }
}

/// Windows keeps reading a sound while it plays, so each one is made once and kept.
type Made = HashMap<(String, String, u32), &'static [u8]>;
static MADE: LazyLock<Mutex<Made>> = LazyLock::new(Default::default);

/// Plays the sound for `kind`, if sounds are on and that one is wanted.
pub fn play(s: &Sounds, kind: &str) {
    if !s.on || !s.wants(kind) {
        return;
    }
    if let Some(file) = s.files.get(kind).filter(|f| !f.is_empty()) {
        let _ = unsafe { PlaySoundW(&HSTRING::from(file.as_str()), None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT) };
        return;
    }
    // steps of ten, so dragging the volume slider cannot pile up copies
    let volume = (s.volume / 10) * 10;
    let data: &'static [u8] = MADE
        .lock()
        .unwrap()
        .entry((s.pack.clone(), kind.to_string(), volume))
        .or_insert_with(|| Box::leak(wav(&s.pack, kind, volume).into_boxed_slice()));
    let _ = unsafe { PlaySoundW(PCWSTR(data.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pack_makes_a_quiet_enough_wav() {
        for pack in ["paper", "glass", "wood"] {
            for kind in KINDS {
                let file = wav(pack, kind, 100);
                assert_eq!(&file[..4], b"RIFF");
                assert_eq!(file.len() - 44, u32::from_le_bytes(file[40..44].try_into().unwrap()) as usize);
                let peak = file[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
                assert!(peak > 3000 && peak <= 30000, "{pack} {kind} {peak}");
            }
        }
        assert!(wav("glass", "snap", 0)[44..].iter().all(|&b| b == 0));
    }
}
