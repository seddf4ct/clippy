//! Runtime dependency + session detection.
use crate::util::which;
use serde::Serialize;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const GSR_FLATPAK_ID: &str = "com.dec05eba.gpu_screen_recorder";

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SessionType {
    Wayland,
    X11,
    Unknown,
}

pub fn session_type() -> SessionType {
    let st = std::env::var("XDG_SESSION_TYPE").unwrap_or_default().to_lowercase();
    if st == "wayland" || std::env::var_os("WAYLAND_DISPLAY").is_some() {
        SessionType::Wayland
    } else if st == "x11" || std::env::var_os("DISPLAY").is_some() {
        SessionType::X11
    } else {
        SessionType::Unknown
    }
}

pub fn desktop() -> String {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".into())
}

/// How to launch gpu-screen-recorder.
#[derive(Clone, Debug, PartialEq)]
pub enum RecorderCmd {
    Native(PathBuf),
    Flatpak,
}

impl RecorderCmd {
    /// `writable_dir` is exposed to the sandbox when running the flatpak.
    pub fn command(&self, writable_dir: &std::path::Path) -> Command {
        match self {
            RecorderCmd::Native(p) => Command::new(p),
            RecorderCmd::Flatpak => {
                let mut c = Command::new("flatpak");
                c.arg("run")
                    .arg("--die-with-parent")
                    .arg(format!("--filesystem={}", writable_dir.display()))
                    .arg("--command=gpu-screen-recorder")
                    .arg(GSR_FLATPAK_ID);
                c
            }
        }
    }
}

pub fn recorder_command() -> Option<RecorderCmd> {
    if let Some(p) = which("gpu-screen-recorder") {
        return Some(RecorderCmd::Native(p));
    }
    if which("flatpak").is_some() {
        let ok = Command::new("flatpak")
            .args(["info", GSR_FLATPAK_ID])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return Some(RecorderCmd::Flatpak);
        }
    }
    None
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct AudioDevice {
    pub name: String,
    pub label: String,
}

/// Microphones / input sources gsr can record (`--list-audio-devices`).
pub fn audio_inputs() -> Vec<AudioDevice> {
    let Some(cmd) = recorder_command() else { return vec![] };
    let Ok(out) = cmd.command(&std::env::temp_dir()).arg("--list-audio-devices").output() else { return vec![] };
    parse_audio_inputs(&String::from_utf8_lossy(&out.stdout))
}

fn parse_audio_inputs(s: &str) -> Vec<AudioDevice> {
    s.lines()
        .filter_map(|l| l.split_once('|'))
        .filter(|(n, _)| !matches!(*n, "default_output" | "default_input") && !n.ends_with(".monitor"))
        .map(|(n, l)| AudioDevice { name: n.into(), label: l.into() })
        .collect()
}

#[test]
fn parses_audio_inputs() {
    let d = parse_audio_inputs("default_output|Default output\ndefault_input|Default input\nalsa_output.x.monitor|Monitor of X\nalsa_input.usb-mic|USB Mic\n");
    assert_eq!(d, [AudioDevice { name: "alsa_input.usb-mic".into(), label: "USB Mic".into() }]);
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DepStatus {
    pub name: String,
    pub found: bool,
    pub detail: Option<String>,
    pub required: bool,
    pub hint: String,
}

fn version_of(bin: &str, arg: &str) -> Option<String> {
    let out = Command::new(bin).arg(arg).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    s.lines().next().map(|l| l.trim().chars().take(80).collect())
}

pub fn check() -> Vec<DepStatus> {
    let mut v = vec![];
    for (bin, hint) in [
        ("ffmpeg", "Install ffmpeg from your distro (needed for export and thumbnails)."),
        ("ffprobe", "Ships with ffmpeg."),
    ] {
        let p = which(bin);
        v.push(DepStatus {
            name: bin.into(),
            found: p.is_some(),
            detail: p.and_then(|_| version_of(bin, "-version")),
            required: true,
            hint: hint.into(),
        });
    }
    let rec = recorder_command();
    v.push(DepStatus {
        name: "gpu-screen-recorder".into(),
        found: rec.is_some(),
        detail: rec.map(|r| match r {
            RecorderCmd::Native(p) => p.to_string_lossy().into_owned(),
            RecorderCmd::Flatpak => format!("flatpak {GSR_FLATPAK_ID}"),
        }),
        required: true,
        hint: format!("Install the distro package or `flatpak install flathub {GSR_FLATPAK_ID}`."),
    });
    v.push(DepStatus {
        name: "xdg-desktop-portal".into(),
        found: which("xdg-desktop-portal").is_some()
            || std::path::Path::new("/usr/libexec/xdg-desktop-portal").exists()
            || std::path::Path::new("/usr/lib/xdg-desktop-portal").exists(),
        detail: Some(format!("{:?} session, {}", session_type(), desktop())),
        required: session_type() == SessionType::Wayland,
        hint: "Needed on Wayland for screen capture and global shortcuts.".into(),
    });
    v
}
