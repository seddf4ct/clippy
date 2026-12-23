use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Allowed replay buffer lengths in seconds (UI presets). Arbitrary values
/// between MIN and MAX are accepted from the config file too.
pub const BUFFER_PRESETS: &[u32] = &[15, 30, 60, 120, 300];
pub const MIN_BUFFER_SECS: u32 = 5;
pub const MAX_BUFFER_SECS: u32 = 600;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Resolution {
    Native,
    P1440,
    P1080,
    P720,
}

impl Resolution {
    pub fn size(self) -> Option<(u32, u32)> {
        match self {
            Resolution::Native => None,
            Resolution::P1440 => Some((2560, 1440)),
            Resolution::P1080 => Some((1920, 1080)),
            Resolution::P720 => Some((1280, 720)),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Medium,
    High,
    VeryHigh,
    Ultra,
}

impl Quality {
    pub fn gsr_name(self) -> &'static str {
        match self {
            Quality::Medium => "medium",
            Quality::High => "high",
            Quality::VeryHigh => "very_high",
            Quality::Ultra => "ultra",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CustomGame {
    pub name: String,
    /// Executable basename, e.g. `eldenring.exe` or `factorio`.
    pub executable: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    /// Accelerator string, e.g. `F8`, `Ctrl+Shift+S`.
    pub hotkey: String,
    pub buffer_secs: u32,
    pub fps: u32,
    pub resolution: Resolution,
    pub quality: Quality,
    /// When set, constant bitrate in kbps instead of a quality preset.
    pub bitrate_kbps: Option<u32>,
    /// `auto`, `h264`, `hevc` or `av1`.
    pub codec: String,
    pub capture_system_audio: bool,
    pub capture_mic: bool,
    /// Voice chat apps (Discord, Vesktop, ...) on their own track.
    pub capture_voice: bool,
    /// PipeWire source name for the mic; empty = default input.
    pub mic_device: String,
    pub clips_dir: PathBuf,
    pub overlay_enabled: bool,
    pub overlay_corner: Corner,
    pub sound_on_save: bool,
    pub sound_on_game: bool,
    /// `chime`, `shutter`, `ping` or `custom` (then `sound_file`).
    pub sound: String,
    pub sound_file: String,
    /// Percent, 0-100.
    pub sound_volume: u32,
    /// Start the replay buffer automatically when a game is detected.
    pub auto_start: bool,
    pub custom_games: Vec<CustomGame>,
    pub poll_interval_ms: u64,
}

impl Default for Config {
    fn default() -> Self {
        let videos = dirs::video_dir()
            .or_else(|| dirs::home_dir().map(|h| h.join("Videos")))
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            hotkey: "F8".into(),
            buffer_secs: 30,
            fps: 60,
            resolution: Resolution::Native,
            quality: Quality::VeryHigh,
            bitrate_kbps: None,
            codec: "auto".into(),
            capture_system_audio: true,
            capture_mic: true,
            capture_voice: true,
            mic_device: String::new(),
            clips_dir: videos.join("Clippy"),
            overlay_enabled: true,
            overlay_corner: Corner::TopRight,
            sound_on_save: true,
            sound_on_game: false,
            sound: "chime".into(),
            sound_file: String::new(),
            sound_volume: 70,
            auto_start: true,
            custom_games: vec![],
            poll_interval_ms: 2000,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("clippy")
            .join("config.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(s) => match serde_json::from_str::<Config>(&s) {
                Ok(c) => c.sanitized(),
                Err(e) => {
                    log::warn!("config parse error ({e}); using defaults");
                    Config::default()
                }
            },
            Err(_) => Config::default(),
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        self.save_to(&Self::path())
    }

    pub fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    /// Clamp values into ranges the recorder accepts.
    pub fn sanitized(mut self) -> Self {
        self.buffer_secs = self.buffer_secs.clamp(MIN_BUFFER_SECS, MAX_BUFFER_SECS);
        self.fps = if self.fps >= 45 { 60 } else { 30 };
        if !matches!(self.codec.as_str(), "auto" | "h264" | "hevc" | "av1") {
            self.codec = "auto".into();
        }
        if self.hotkey.trim().is_empty() {
            self.hotkey = "F8".into();
        }
        if !matches!(self.sound.as_str(), "chime" | "shutter" | "ping" | "custom") {
            self.sound = "chime".into();
        }
        self.sound_volume = self.sound_volume.min(100);
        self.poll_interval_ms = self.poll_interval_ms.clamp(500, 10_000);
        if let Some(b) = self.bitrate_kbps {
            self.bitrate_kbps = Some(b.clamp(1_000, 150_000));
        }
        self
    }

    /// True if a change between `self` and `other` requires restarting the
    /// capture process (the ring buffer length is fixed at spawn time).
    pub fn capture_differs(&self, other: &Config) -> bool {
        self.buffer_secs != other.buffer_secs
            || self.fps != other.fps
            || self.resolution != other.resolution
            || self.quality != other.quality
            || self.bitrate_kbps != other.bitrate_kbps
            || self.codec != other.codec
            || self.capture_system_audio != other.capture_system_audio
            || self.capture_mic != other.capture_mic
            || self.capture_voice != other.capture_voice
            || self.mic_device != other.mic_device
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_sanitize() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.json");
        let mut c = Config::default();
        c.buffer_secs = 9999;
        c.fps = 50;
        c.codec = "mpeg2".into();
        c.sound = "airhorn".into();
        c.sound_volume = 400;
        c.save_to(&p).unwrap();
        let back = Config::load_from(&p);
        assert_eq!(back.buffer_secs, MAX_BUFFER_SECS);
        assert_eq!(back.fps, 60);
        assert_eq!(back.codec, "auto");
        assert_eq!((back.sound.as_str(), back.sound_volume), ("chime", 100));
    }

    #[test]
    fn partial_config_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.json");
        std::fs::write(&p, r#"{"bufferSecs": 120, "hotkey": "Ctrl+Shift+S"}"#).unwrap();
        let c = Config::load_from(&p);
        assert_eq!(c.buffer_secs, 120);
        assert_eq!(c.hotkey, "Ctrl+Shift+S");
        assert_eq!(c.fps, 60);
    }

    #[test]
    fn capture_diff() {
        let a = Config::default();
        let mut b = a.clone();
        b.overlay_corner = Corner::BottomLeft;
        assert!(!a.capture_differs(&b));
        b.buffer_secs = 60;
        assert!(a.capture_differs(&b));
    }
}
