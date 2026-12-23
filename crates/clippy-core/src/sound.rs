//! Notification sounds, played by `pw-play` (PipeWire) or `paplay`
//! (PulseAudio) on the default output, mixed alongside everything else.
use crate::config::Config;
use crate::util::which;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const COOLDOWN: Duration = Duration::from_millis(500);
/// A custom file could be a whole song.
const MAX_LEN: Duration = Duration::from_secs(5);

const CHIME: (&str, &[u8]) = ("chime.wav", include_bytes!("../assets/chime.wav"));
const SHUTTER: (&str, &[u8]) = ("shutter.wav", include_bytes!("../assets/shutter.wav"));
const PING: (&str, &[u8]) = ("ping.wav", include_bytes!("../assets/ping.wav"));
const GAME: (&str, &[u8]) = ("game.wav", include_bytes!("../assets/game.wav"));

struct Playing {
    child: Child,
    since: Instant,
}
static PLAYING: Mutex<Option<Playing>> = Mutex::new(None);

pub fn clip_saved(cfg: &Config) {
    if !cfg.sound_on_save {
        return;
    }
    let r = file_for(&cfg.sound, &cfg.sound_file).or_else(|e| {
        log::warn!("{e}; using the chime");
        builtin(CHIME)
    });
    if let Err(e) = r.and_then(|f| play(&f, cfg.sound_volume)) {
        log::warn!("clip sound: {e}");
    }
}

pub fn game_detected(cfg: &Config) {
    if !cfg.sound_on_game {
        return;
    }
    if let Err(e) = builtin(GAME).and_then(|f| play(&f, cfg.sound_volume)) {
        log::warn!("game sound: {e}");
    }
}

/// Plays a sound for the settings page. Blocks briefly to report a file the
/// player can't decode.
pub fn preview(sound: &str, custom: &str, volume: u32) -> anyhow::Result<()> {
    play(&file_for(sound, custom)?, volume)?;
    std::thread::sleep(Duration::from_millis(300));
    if let Some(p) = PLAYING.lock().unwrap().as_mut() {
        if p.child.try_wait()?.is_some_and(|s| !s.success()) {
            anyhow::bail!("this sound could not be played");
        }
    }
    Ok(())
}

fn file_for(sound: &str, custom: &str) -> anyhow::Result<PathBuf> {
    match sound {
        "custom" => {
            let p = PathBuf::from(custom);
            anyhow::ensure!(p.is_absolute() && p.is_file(), "sound file not found: {custom}");
            Ok(p)
        }
        "shutter" => builtin(SHUTTER),
        "ping" => builtin(PING),
        _ => builtin(CHIME),
    }
}

/// The players need a real file, so the embedded sound is unpacked once.
fn builtin((name, data): (&str, &[u8])) -> anyhow::Result<PathBuf> {
    let dir = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("clippy/sounds");
    let f = dir.join(name);
    if std::fs::read(&f).ok().as_deref() != Some(data) {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&f, data)?;
    }
    Ok(f)
}

/// Both players identify as "clippy", which the recorder's game track
/// excludes, so the sound never ends up in the next clip.
fn player_args(pipewire: bool, file: &Path, volume: u32) -> Vec<String> {
    let v = volume.min(100);
    let mut a: Vec<String> = if pipewire {
        vec![
            "--latency=20ms".into(),
            "--media-role=Notification".into(),
            format!("--volume={:.2}", v as f64 / 100.0),
            // Without restore-props=false WirePlumber replaces our volume with a remembered one.
            "-P".into(),
            r#"{ "application.name": "clippy", "node.name": "clippy", "state.restore-props": false }"#.into(),
        ]
    } else {
        vec!["--client-name=clippy".into(), "--latency-msec=20".into(), "--property=media.role=event".into(), format!("--volume={}", v * 65536 / 100)]
    };
    a.push(file.to_string_lossy().into_owned());
    a
}

fn play(file: &Path, volume: u32) -> anyhow::Result<()> {
    if volume == 0 {
        return Ok(());
    }
    let mut cur = PLAYING.lock().unwrap();
    if cur.as_ref().is_some_and(|p| p.since.elapsed() < COOLDOWN) {
        return Ok(());
    }
    let (bin, pipewire) = which("pw-play")
        .map(|b| (b, true))
        .or_else(|| which("paplay").map(|b| (b, false)))
        .ok_or_else(|| anyhow::anyhow!("no audio player found (install pipewire-bin or pulseaudio-utils)"))?;
    if let Some(mut old) = cur.take() {
        stop(&mut old.child);
    }
    let child = Command::new(bin)
        .args(player_args(pipewire, file, volume))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let id = child.id();
    *cur = Some(Playing { child, since: Instant::now() });
    std::thread::spawn(move || {
        std::thread::sleep(MAX_LEN);
        let mut cur = PLAYING.lock().unwrap();
        if cur.as_ref().is_some_and(|p| p.child.id() == id) {
            stop(&mut cur.take().unwrap().child);
        }
    });
    Ok(())
}

fn stop(c: &mut Child) {
    let _ = c.kill();
    let _ = c.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_are_tagged_as_clippy() {
        let pw = player_args(true, Path::new("/a b.wav"), 250).join(" ");
        assert!(pw.contains("--volume=1.00") && pw.contains(r#""application.name": "clippy""#) && pw.ends_with("/a b.wav"), "{pw}");
        let pa = player_args(false, Path::new("/a.wav"), 50).join(" ");
        assert!(pa.contains("--client-name=clippy") && pa.contains("--volume=32768"), "{pa}");
    }

    #[test]
    fn custom_file_must_exist() {
        assert!(file_for("custom", "").is_err());
        assert!(file_for("custom", "/nope/x.wav").is_err());
        let f = tempfile::NamedTempFile::new().unwrap();
        assert_eq!(file_for("custom", f.path().to_str().unwrap()).unwrap(), f.path());
    }
}
