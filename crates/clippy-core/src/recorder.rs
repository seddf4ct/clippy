//! Replay-buffer recorder driving `gpu-screen-recorder -r <secs>`.
//!
//! gpu-screen-recorder keeps the last N seconds of encoded video in RAM
//! (encoding happens on the GPU: NVENC / VAAPI), and writes them to disk on
//! SIGUSR1, printing the saved path on stdout. That is the lowest-overhead
//! ring buffer available on Linux and works on Wayland via the ScreenCast
//! portal (`-w portal`) or on X11 (`-w screen`).
use crate::config::Config;
use crate::deps::{recorder_command, SessionType};
use serde::Serialize;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// PipeWire application names of voice chat clients (Discord's voice stream
/// shows up as "WEBRTC VoiceEngine"). Matching is case-insensitive.
const VOICE_APPS: &[&str] = &["discord", "WEBRTC VoiceEngine", "vesktop", "webcord", "armcord", "TeamSpeak", "ts3client", "Mumble"];

/// One (label, gsr `-a` source) per audio track, in track order. Apps that
/// are not running yet are fine: gsr picks them up when they start.
pub fn audio_sources(cfg: &Config) -> Vec<(&'static str, String)> {
    let mut out = vec![];
    if cfg.capture_system_audio {
        // Everything except voice apps and Clippy's own editor playback.
        let mut skip: Vec<&str> = vec!["clippy"];
        if cfg.capture_voice {
            skip.extend(VOICE_APPS);
        }
        out.push(("game", skip.iter().map(|a| format!("app-inverse:{a}")).collect::<Vec<_>>().join("|")));
    }
    if cfg.capture_mic {
        let dev = cfg.mic_device.trim();
        out.push(("mic", if dev.is_empty() { "default_input".into() } else { format!("device:{dev}") }));
    }
    if cfg.capture_voice {
        out.push(("voice", VOICE_APPS.iter().map(|a| format!("app:{a}")).collect::<Vec<_>>().join("|")));
    }
    out
}

pub fn build_args(cfg: &Config, session: SessionType, out_dir: &Path) -> Vec<String> {
    let mut a: Vec<String> = vec![];
    let mut push = |s: &str| a.push(s.to_string());
    match session {
        SessionType::X11 => {
            push("-w");
            push("screen");
        }
        _ => {
            push("-w");
            push("portal");
            // Ask the portal once, then reuse the grant.
            push("-restore-portal-session");
            push("yes");
        }
    }
    push("-c");
    push("mp4");
    push("-f");
    push(&cfg.fps.to_string());
    push("-r");
    push(&cfg.buffer_secs.to_string());
    push("-k");
    push(&cfg.codec);
    match cfg.bitrate_kbps {
        Some(kbps) => {
            push("-bm");
            push("cbr");
            push("-q");
            push(&kbps.to_string());
        }
        None => {
            push("-q");
            push(cfg.quality.gsr_name());
        }
    }
    if let Some((w, h)) = cfg.resolution.size() {
        push("-s");
        push(&format!("{w}x{h}"));
    }
    // Each -a is its own audio track in the container.
    for (_, src) in audio_sources(cfg) {
        push("-a");
        push(&src);
    }
    push("-cursor");
    push("yes");
    push("-v");
    push("no");
    push("-o");
    push(&out_dir.to_string_lossy());
    a
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecorderStatus {
    pub running: bool,
    pub buffer_secs: u32,
    pub fps: u32,
    pub since_ms: Option<u64>,
    pub last_error: Option<String>,
}

pub struct Recorder {
    child: Option<Child>,
    saved_rx: Option<Receiver<PathBuf>>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    started: Option<(Instant, u64)>,
    active_cfg: Option<Config>,
    out_dir: PathBuf,
    last_error: Option<String>,
}

impl Recorder {
    pub fn new(out_dir: PathBuf) -> Self {
        Self {
            child: None,
            saved_rx: None,
            stderr_tail: Arc::new(Mutex::new(VecDeque::new())),
            started: None,
            active_cfg: None,
            out_dir,
            last_error: None,
        }
    }

    pub fn out_dir(&self) -> &Path {
        &self.out_dir
    }

    pub fn set_out_dir(&mut self, dir: PathBuf) {
        self.out_dir = dir;
    }

    pub fn is_running(&mut self) -> bool {
        if let Some(c) = &mut self.child {
            match c.try_wait() {
                Ok(None) => return true,
                Ok(Some(status)) => {
                    let tail: Vec<String> = self.stderr_tail.lock().unwrap().iter().cloned().collect();
                    self.last_error = Some(format!("gpu-screen-recorder exited ({status}): {}", tail.join(" | ")));
                    log::warn!("{}", self.last_error.as_deref().unwrap_or_default());
                }
                Err(_) => {}
            }
            self.child = None;
            self.started = None;
        }
        false
    }

    pub fn status(&mut self) -> RecorderStatus {
        let running = self.is_running();
        let cfg = self.active_cfg.clone().unwrap_or_default();
        RecorderStatus {
            running,
            buffer_secs: cfg.buffer_secs,
            fps: cfg.fps,
            since_ms: self.started.map(|(_, ms)| ms),
            last_error: self.last_error.clone(),
        }
    }

    pub fn active_config(&self) -> Option<&Config> {
        self.active_cfg.as_ref()
    }

    /// Labels of the running capture's audio tracks, in track order.
    pub fn track_labels(&self) -> Vec<String> {
        self.active_cfg.as_ref().map(|c| audio_sources(c).into_iter().map(|(l, _)| l.to_string()).collect()).unwrap_or_default()
    }

    pub fn start(&mut self, cfg: &Config, session: SessionType) -> anyhow::Result<()> {
        if self.is_running() {
            return Ok(());
        }
        let cmd = recorder_command().ok_or_else(|| anyhow::anyhow!("gpu-screen-recorder is not installed"))?;
        std::fs::create_dir_all(&self.out_dir)?;
        let args = build_args(cfg, session, &self.out_dir);
        log::info!("starting recorder: {cmd:?} {}", args.join(" "));
        let mut c = cmd.command(&self.out_dir);
        c.args(&args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = crate::util::spawn_tied(c)?;

        let (tx, rx) = mpsc::channel();
        let stdout = child.stdout.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let p = PathBuf::from(line.trim());
                if p.extension().map(|e| e == "mp4").unwrap_or(false) && tx.send(p).is_err() {
                    break;
                }
            }
        });
        let tail = self.stderr_tail.clone();
        tail.lock().unwrap().clear();
        let stderr = child.stderr.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                log::debug!("gsr: {line}");
                let mut t = tail.lock().unwrap();
                t.push_back(line);
                while t.len() > 8 {
                    t.pop_front();
                }
            }
        });
        self.child = Some(child);
        self.saved_rx = Some(rx);
        self.started = Some((Instant::now(), crate::util::now_millis()));
        self.active_cfg = Some(cfg.clone());
        self.last_error = None;
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            for pid in signal_targets(c.id()) {
                unsafe { libc::kill(pid as i32, libc::SIGINT) };
            }
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if let Ok(Some(_)) = c.try_wait() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
        self.saved_rx = None;
        self.started = None;
        self.active_cfg = None;
    }

    /// Restart with new settings (ring buffer length is fixed per process).
    pub fn restart(&mut self, cfg: &Config, session: SessionType) -> anyhow::Result<()> {
        self.stop();
        self.start(cfg, session)
    }

    /// Flush the ring buffer to disk. Blocks up to `timeout`.
    pub fn save(&mut self, timeout: Duration) -> anyhow::Result<PathBuf> {
        if !self.is_running() {
            anyhow::bail!("replay buffer is not running");
        }
        let pid = self.child.as_ref().unwrap().id();
        let rx = self.saved_rx.as_ref().unwrap();
        while rx.try_recv().is_ok() {}
        let requested = SystemTime::now() - Duration::from_secs(1);
        for p in signal_targets(pid) {
            unsafe { libc::kill(p as i32, libc::SIGUSR1) };
        }
        match rx.recv_timeout(timeout) {
            Ok(p) if p.exists() => Ok(p),
            _ => newest_mp4_since(&self.out_dir, requested)
                .ok_or_else(|| anyhow::anyhow!("recorder did not report a saved file")),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The process(es) to signal. Natively the child *is* the recorder. Under
/// `flatpak run` the real recorder is a grandchild, and the wrapper must NOT
/// be signalled: SIGUSR1's default action would kill it (and, through
/// --die-with-parent, the recorder).
fn signal_targets(root: u32) -> Vec<u32> {
    let found = recorder_descendants(root);
    if found.is_empty() { vec![root] } else { found }
}

fn recorder_descendants(root: u32) -> Vec<u32> {
    let mut parent_of: Vec<(u32, u32, String)> = vec![];
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
            let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
            let (Some(l), Some(r)) = (stat.find('('), stat.rfind(')')) else { continue };
            let comm = stat[l + 1..r].to_string();
            let ppid = stat[r + 2..].split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
            parent_of.push((pid, ppid, comm));
        }
    }
    let mut out = vec![];
    let mut frontier = vec![root];
    while let Some(p) = frontier.pop() {
        for (pid, ppid, comm) in &parent_of {
            if *ppid == p {
                frontier.push(*pid);
                if comm.starts_with("gpu-screen-reco") {
                    out.push(*pid);
                }
            }
        }
    }
    out
}

fn newest_mp4_since(dir: &Path, since: SystemTime) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().map(|x| x == "mp4").unwrap_or(false))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(m, _)| *m >= since)
        .max_by_key(|(m, _)| *m)
        .map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Quality, Resolution};

    #[test]
    fn args_wayland_two_tracks() {
        let mut c = Config::default();
        c.buffer_secs = 60;
        c.quality = Quality::Ultra;
        let a = build_args(&c, SessionType::Wayland, Path::new("/tmp/out"));
        let s = a.join(" ");
        assert!(s.starts_with("-w portal -restore-portal-session yes -c mp4 -f 60 -r 60"));
        assert!(s.contains("-q ultra"));
        assert!(s.contains("-a app-inverse:clippy|app-inverse:discord|"));
        assert!(s.contains(" -a default_input -a app:discord|app:WEBRTC VoiceEngine|"));
        c.capture_voice = false;
        c.mic_device = "alsa_input.usb-x".into();
        let s = build_args(&c, SessionType::Wayland, Path::new("/tmp/out")).join(" ");
        assert!(s.contains("-a app-inverse:clippy -a device:alsa_input.usb-x -cursor"));
        let labels: Vec<_> = audio_sources(&c).into_iter().map(|(l, _)| l).collect();
        assert_eq!(labels, ["game", "mic"]);
        assert!(s.ends_with("-o /tmp/out"));
        assert!(!s.contains("-s "));
    }

    #[test]
    fn args_x11_cbr_scaled_no_mic() {
        let mut c = Config::default();
        c.bitrate_kbps = Some(12000);
        c.resolution = Resolution::P720;
        c.capture_mic = false;
        c.fps = 30;
        let s = build_args(&c, SessionType::X11, Path::new("/o")).join(" ");
        assert!(s.starts_with("-w screen -c mp4 -f 30"));
        assert!(s.contains("-bm cbr -q 12000"));
        assert!(s.contains("-s 1280x720"));
        assert!(s.contains("-a app-inverse:clippy") && !s.contains("default_input"));
    }

    #[test]
    fn save_without_running_fails() {
        let mut r = Recorder::new(PathBuf::from("/tmp"));
        assert!(r.save(Duration::from_millis(10)).is_err());
        assert!(!r.status().running);
    }
}
