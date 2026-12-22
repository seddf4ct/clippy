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
    let clip = lib.ingest(&raw, Some(&game)).unwrap();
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
    let plan = trim::export(&ExportRequest { input: clip.path.clone(), output: None, start: 2.0, end: 6.0, crop: None }, |p| progress.push(p)).unwrap();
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
    let plan = trim::export(&ExportRequest { input: clip.path.clone(), output: None, start: 1.0, end: 4.0, crop: Some(crop) }, |_| {}).unwrap();
    assert_eq!(plan.mode, "crop");
    eprintln!("crop encoder: {:?} (best: {})", plan.encoder, enc.label());
    let m = trim::probe(&plan.output).unwrap();
    assert_eq!((m.width, m.height, m.audio_tracks), (404, 720, 2));
    assert!((m.duration - 3.0).abs() < 0.2, "duration {}", m.duration);

    // Library scan sees all three, newest first, grouped by game folder.
    let clips = lib.scan();
    assert_eq!(clips.len(), 3);
    assert!(clips.iter().all(|c| c.meta.game_name == "Elden Ring"));

    // Rename + trash
    let renamed = lib.set_title(&clip.path, "Malenia no-hit").unwrap();
    assert_eq!(renamed.title, "Malenia no-hit");
    assert!(lib.ensure_inside(Path::new("/etc/passwd")).is_err());
}
