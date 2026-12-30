//! Data for wallpapers and widgets: sound spectrum, what is playing, system load.
//! Audio is analysed in memory and never stored or sent anywhere.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Sessions;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

pub const BANDS: usize = 32;
const WINDOW: usize = 1024;

/// Loudness of one frequency (Goertzel), 0..1 on a decibel scale.
fn band(samples: &[f32], freq: f32, rate: f32) -> f32 {
    let k = 2.0 * (std::f32::consts::TAU * freq / rate).cos();
    let (mut a, mut b) = (0.0f32, 0.0f32);
    for (i, s) in samples.iter().enumerate() {
        let hann = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / samples.len() as f32).cos();
        (a, b) = (s * hann + k * a - b, a);
    }
    let power = (a * a + b * b - k * a * b).max(0.0).sqrt() / (samples.len() as f32 / 4.0);
    ((20.0 * power.max(1e-6).log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

pub fn spectrum(samples: &[f32], rate: f32) -> [f32; BANDS] {
    std::array::from_fn(|i| band(samples, 40.0 * (12000.0f32 / 40.0).powf(i as f32 / (BANDS - 1) as f32), rate))
}

#[derive(Default)]
pub struct Audio {
    wanted: AtomicBool,
    pub levels: Mutex<[f32; BANDS]>,
}

impl Audio {
    pub fn start() -> Arc<Audio> {
        let audio = Arc::new(Audio::default());
        let shared = audio.clone();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            loop {
                if shared.wanted.load(Ordering::Relaxed) {
                    // fails when the output device changes; just open it again
                    let _ = unsafe { capture(&shared) };
                    *shared.levels.lock().unwrap() = [0.0; BANDS];
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        audio
    }

    pub fn listen(&self, on: bool) {
        self.wanted.store(on, Ordering::Relaxed);
    }
}

unsafe fn capture(audio: &Audio) -> windows::core::Result<()> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = client.GetMixFormat()?;
        let (channels, rate, bits) = ((*format).nChannels as usize, (*format).nSamplesPerSec as f32, (*format).wBitsPerSample);
        let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, format, None);
        CoTaskMemFree(Some(format as *const _));
        init?;
        if bits != 32 || channels == 0 {
            return Ok(()); // shared mode mixes in 32-bit float on current Windows
        }
        let stream: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let mut ring: Vec<f32> = vec![];
        let mut quiet = 0;
        while audio.wanted.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(33));
            let mut got = false;
            while stream.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                stream.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                    let all = std::slice::from_raw_parts(data as *const f32, frames as usize * channels);
                    ring.extend(all.chunks(channels).map(|c| c[0]));
                    got = true;
                }
                stream.ReleaseBuffer(frames)?;
            }
            if ring.len() > WINDOW {
                ring.drain(..ring.len() - WINDOW);
            }
            quiet = if got { 0 } else { quiet + 1 };
            let mut levels = audio.levels.lock().unwrap();
            if quiet > 3 {
                levels.iter_mut().for_each(|l| *l *= 0.8);
            } else if ring.len() == WINDOW {
                for (old, new) in levels.iter_mut().zip(spectrum(&ring, rate)) {
                    *old = new.max(*old * 0.85); // fall slowly, rise at once
                }
            }
        }
        client.Stop()
    }
}

#[derive(serde::Serialize, Clone, Default)]
pub struct Playing {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

/// What was playing when last read.
#[derive(Default)]
struct Media {
    seen: Option<Playing>,
    asked: Option<Instant>,
    /// counts finished readings, so the first caller can wait for one
    readings: u64,
}

static MEDIA: Mutex<Media> = Mutex::new(Media { seen: None, asked: None, readings: 0 });

fn read(sessions: &Sessions) -> Option<Playing> {
    let session = sessions.GetCurrentSession().ok()?;
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let status = session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?;
    let playing = status == windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    Some(Playing { title: props.Title().ok()?.to_string(), artist: props.Artist().ok()?.to_string(), playing })
}

/// The only thread that talks to Windows' media service, over one connection.
/// Asking afresh each time left thousands of threads behind, and a service that
/// stops answering would otherwise catch every caller.
fn watch_media() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut sessions: Option<Sessions> = None;
            loop {
                let wanted = MEDIA.lock().unwrap().asked.is_some_and(|t| t.elapsed() < Duration::from_secs(10));
                if wanted {
                    if sessions.is_none() {
                        sessions = Sessions::RequestAsync().ok().and_then(|r| r.get().ok());
                    }
                    let seen = sessions.as_ref().and_then(read);
                    let mut m = MEDIA.lock().unwrap();
                    m.seen = seen;
                    m.readings += 1;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    });
}

pub fn now_playing() -> Option<Playing> {
    let before = {
        let mut m = MEDIA.lock().unwrap();
        // after a quiet spell the stored answer is stale
        if !m.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
            m.seen = None;
        }
        m.asked = Some(Instant::now());
        m.seen.is_none().then_some(m.readings)
    };
    watch_media();
    if let Some(before) = before {
        // give the worker a moment, but never wait on Windows itself
        let start = Instant::now();
        while MEDIA.lock().unwrap().readings == before && start.elapsed() < Duration::from_millis(700) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    MEDIA.lock().unwrap().seen.clone()
}

#[derive(Default)]
pub struct Cpu {
    idle: u64,
    total: u64,
}

impl Cpu {
    /// Percent busy since the previous call.
    pub fn sample(&mut self) -> u32 {
        let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.is_err() {
            return 0;
        }
        let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        let (idle, total) = (n(i), n(k) + n(u));
        let (di, dt) = (idle - self.idle, total - self.total);
        (self.idle, self.total) = (idle, total);
        (100 * dt.saturating_sub(di)).checked_div(dt).unwrap_or(0) as u32
    }
}

pub fn memory_percent() -> u32 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    m.dwMemoryLoad
}

/// Speaker volume in percent, and whether it is muted.
pub fn volume() -> Option<(u32, bool)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        let level = (volume.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u32;
        Some((level, volume.GetMute().ok()?.as_bool()))
    }
}

pub fn set_volume(percent: u32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let level = || -> windows::core::Result<()> {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            volume.SetMasterVolumeLevelScalar(percent.min(100) as f32 / 100.0, std::ptr::null())
        };
        let _ = level();
    }
}

/// Percent used and free gigabytes of the system drive.
pub fn disk() -> Option<(u32, u64)> {
    let (mut free, mut total) = (0u64, 0u64);
    unsafe {
        windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(windows::core::w!("C:\\"), Some(&mut free), Some(&mut total), None)
    }
    .ok()?;
    Some((((total - free) * 100).checked_div(total)? as u32, free >> 30))
}

/// Charge in percent and whether it is plugged in; nothing on a desktop PC.
pub fn battery() -> Option<(u32, bool)> {
    let mut p = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut p) }.ok()?;
    (p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100).then_some((p.BatteryLifePercent as u32, p.ACLineStatus == 1))
}

pub fn on_battery() -> bool {
    let mut p = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut p) }.is_ok() && p.ACLineStatus == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectrum_finds_the_tone() {
        let tone: Vec<f32> = (0..WINDOW).map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / 48000.0).sin()).collect();
        let s = spectrum(&tone, 48000.0);
        let loudest = (0..BANDS).max_by(|&a, &b| s[a].total_cmp(&s[b])).unwrap();
        let freq = 40.0 * 300.0f32.powf(loudest as f32 / 31.0);
        assert!((800.0..1250.0).contains(&freq), "{freq}");
        assert!(spectrum(&[0.0; WINDOW], 48000.0).iter().all(|&v| v == 0.0));
    }
}
