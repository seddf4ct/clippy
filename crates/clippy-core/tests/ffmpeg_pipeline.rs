//! End-to-end: fake replay save -> library ingest -> thumbnail -> trim (copy)
//! -> crop (GPU/software re-encode). Skips when ffmpeg is missing.
use clippy_core::games::GameInfo;
use clippy_core::library::Library;
use clippy_core::trim::{self, CropRect, ExportRequest};
use std::path::Path;
use std::process::Command;

fn have_ffmpeg() -> bool {
    clippy_core::util::which("ffmpeg").is_some() && clippy_core::util::which("ffprobe").is_some()
}

/// 10 s 1280x720@60 with two audio tracks (game + mic), like gpu-screen-recorder writes.
fn make_clip(path: &Path) {
    let ok = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=60:d=10",
            "-f", "lavfi", "-i", "sine=f=440:d=10",
            "-f", "lavfi", "-i", "sine=f=880:d=10",
            "-map", "0:v", "-map", "1:a", "-map", "2:a",
            "-c:v", "libx264", "-preset", "ultrafast", "-g", "60", "-c:a", "aac"])
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

#[test]
fn pipeline() {
    if !have_ffmpeg() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let lib = Library::with_thumb_dir(t.path().join("Clippy"), t.path().join("thumbs"));
    std::fs::create_dir_all(lib.incoming_dir()).unwrap();
    let raw = lib.incoming_dir().join("Replay_2026-12-13_10-00-00.mp4");
    make_clip(&raw);

    let game = GameInfo {
        id: "elden-ring".into(), name: "Elden Ring".into(), steam_app_id: Some(1245620),
        cover: None, pid: 1, exe: "eldenring.exe".into(), source: "database".into(),
    };
    let clip = lib.ingest(&raw, Some(&game), vec!["game".into(), "mic".into()]).unwrap();
    assert!(!raw.exists());
    assert!(clip.path.starts_with(t.path().join("Clippy/Elden Ring")));
    let media = clip.meta.media.clone().unwrap();
    assert_eq!((media.width, media.height, media.audio_tracks), (1280, 720, 2));
    assert!((media.duration - 10.0).abs() < 0.2);

    let thumb = lib.thumbnail(&clip.path).unwrap();
    assert!(thumb.metadata().unwrap().len() > 1000);
    assert_eq!(lib.thumbnail(&clip.path).unwrap(), thumb, "thumbnail is cached");

    // Trim only -> stream copy
    let mut progress = vec![];
    let plan = trim::export(&ExportRequest { input: clip.path.clone(), output: None, start: 2.0, end: 6.0, crop: None, volumes: None }, |p| progress.push(p)).unwrap();
    assert_eq!(plan.mode, "copy");
    let m = trim::probe(&plan.output).unwrap();
    assert_eq!(m.audio_tracks, 2, "both audio tracks survive");
    assert!((m.duration - 4.0).abs() < 1.1, "duration {}", m.duration);
    assert_eq!(progress.last().copied(), Some(1.0));
    let exported = lib.register_export(&clip.path, &plan.output).unwrap();
    assert_eq!(exported.meta.game_name, "Elden Ring");
    assert_eq!(exported.meta.origin, "export");

    // 9:16 crop -> re-encode with the best working encoder
    let enc = trim::best_encoder();
    eprintln!("encoders: {:?}", trim::available_encoders());
    let crop = CropRect { x: 438, y: 0, w: 405, h: 720 };
    let plan = trim::export(&ExportRequest { input: clip.path.clone(), output: None, start: 1.0, end: 4.0, crop: Some(crop), volumes: None }, |_| {}).unwrap();
    assert_eq!(plan.mode, "crop");
    eprintln!("crop encoder: {:?} (best: {})", plan.encoder, enc.label());
    let m = trim::probe(&plan.output).unwrap();
    assert_eq!((m.width, m.height, m.audio_tracks), (404, 720, 2));
    assert!((m.duration - 3.0).abs() < 0.2, "duration {}", m.duration);

    // Library scan sees all three, newest first, grouped by game folder.
    let clips = lib.scan();
    assert_eq!(clips.len(), 3);
    assert!(clips.iter().all(|c| c.meta.game_name == "Elden Ring"));

    // Editor track split: one stream-copied file per track, cached.
    let tracks = trim::extract_tracks(&clip.path).unwrap();
    assert_eq!(tracks.len(), 2);
    for f in &tracks {
        let m = trim::probe(f).unwrap();
        assert_eq!((m.audio_tracks, m.width), (1, 0), "{f:?}");
    }
    let mtime = tracks[0].metadata().unwrap().modified().unwrap();
    assert_eq!(trim::extract_tracks(&clip.path).unwrap(), tracks);
    assert_eq!(tracks[0].metadata().unwrap().modified().unwrap(), mtime, "second open reuses the split");
    trim::release_tracks(&clip.path);
    assert!(!tracks[0].exists());

    // Mixer levels baked into one stereo AAC track, trim (copy) and crop.
    for crop in [None, Some(crop)] {
        let req = ExportRequest { input: clip.path.clone(), output: None, start: 1.0, end: 4.0, crop, volumes: Some(vec![0.5, 2.0]) };
        let plan = trim::export(&req, |_| {}).unwrap();
        let m = trim::probe(&plan.output).unwrap();
        assert_eq!(m.audio_tracks, 1, "{:?}", plan.args);
        assert!((m.duration - 3.0).abs() < 1.1, "duration {}", m.duration);
        let out = Command::new("ffprobe").args(["-v", "error", "-select_streams", "a", "-show_entries", "stream=codec_name,channels", "-of", "csv=p=0"]).arg(&plan.output).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "aac,2");
        assert_eq!(lib.register_export(&clip.path, &plan.output).unwrap().meta.audio_labels, ["mix"]);
    }
    // Original untouched.
    assert_eq!(trim::probe(&clip.path).unwrap().audio_tracks, 2);

    // Rename + trash
    let renamed = lib.set_title(&clip.path, "Malenia no-hit").unwrap();
    assert_eq!(renamed.title, "Malenia no-hit");
    assert!(lib.ensure_inside(Path::new("/etc/passwd")).is_err());
}
