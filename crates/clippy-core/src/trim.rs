//! Clip export via ffmpeg.
//!
//! * Trim only  -> stream copy (`-c copy`): instant, no quality loss. Cuts
//!   snap to the nearest preceding keyframe, which is standard for
//!   copy-mode trimmers.
//! * Crop       -> re-encode on the GPU when possible: NVENC, then VAAPI,
//!   then libx264.
//! * Audio: with per-track volumes, all tracks are mixed (levels baked in)
//!   into one AAC stereo track; otherwise they are copied untouched.
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl CropRect {
    /// Clamp into the source frame and round to even sizes (yuv420 needs it).
    pub fn normalized(self, src_w: u32, src_h: u32) -> CropRect {
        let even = |v: u32| v & !1;
        let w = even(self.w.clamp(16, src_w));
        let h = even(self.h.clamp(16, src_h));
        let x = even(self.x.min(src_w - w));
        let y = even(self.y.min(src_h - h));
        CropRect { x, y, w, h }
    }

    pub fn is_full_frame(&self, src_w: u32, src_h: u32) -> bool {
        self.x == 0 && self.y == 0 && self.w >= src_w.saturating_sub(1) && self.h >= src_h.saturating_sub(1)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum VideoEncoder {
    Nvenc,
    Vaapi { device: String },
    Software,
}

impl VideoEncoder {
    pub fn label(&self) -> String {
        match self {
            VideoEncoder::Nvenc => "NVENC (h264_nvenc)".into(),
            VideoEncoder::Vaapi { device } => format!("VAAPI (h264_vaapi, {device})"),
            VideoEncoder::Software => "Software (libx264)".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    pub input: PathBuf,
    pub output: Option<PathBuf>,
    pub start: f64,
    pub end: f64,
    pub crop: Option<CropRect>,
    /// Per-track gain (0 = muted, 1 = 100%, max 2). None = copy tracks as-is.
    #[serde(default)]
    pub volumes: Option<Vec<f64>>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExportPlan {
    pub mode: String,
    pub encoder: Option<String>,
    pub args: Vec<String>,
    pub output: PathBuf,
    pub duration: f64,
}

/// Audio part of the ffmpeg args: copy every track, or bake the levels into
/// one AAC stereo track via `volume` + `amix`.
fn audio_args(volumes: Option<&[f64]>, tracks: u32) -> Vec<String> {
    let vols: Vec<f64> = volumes.unwrap_or_default().iter().take(tracks as usize).map(|v| v.clamp(0.0, 2.0)).collect();
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    if vols.is_empty() || (tracks == 1 && vols[0] == 1.0) {
        return s(&["-map", "0:a?", "-c:a", "copy"]);
    }
    let live: Vec<(usize, f64)> = vols.into_iter().enumerate().filter(|(_, v)| *v > 0.0).collect();
    if live.is_empty() {
        return s(&["-an"]);
    }
    let mut f: String = live.iter().map(|(i, v)| format!("[0:a:{i}]volume={v:.3}[a{i}];")).collect();
    f += &live.iter().map(|(i, _)| format!("[a{i}]")).collect::<String>();
    f += &format!("amix=inputs={}:duration=longest:normalize=0[aout]", live.len());
    s(&["-filter_complex", &f, "-map", "[aout]", "-c:a", "aac", "-b:a", "192k", "-ac", "2"])
}

fn ts(v: f64) -> String {
    format!("{:.3}", v.max(0.0))
}

/// Pure: decide mode and build the ffmpeg argument list.
pub fn plan(req: &ExportRequest, src: &MediaInfo, encoder: &VideoEncoder, output: PathBuf) -> anyhow::Result<ExportPlan> {
    let end = if src.duration > 0.0 { req.end.min(src.duration) } else { req.end };
    let start = req.start.max(0.0);
    anyhow::ensure!(end - start >= 0.1, "selection is too short");
    let dur = end - start;
    let crop = req
        .crop
        .map(|c| c.normalized(src.width.max(16), src.height.max(16)))
        .filter(|c| !c.is_full_frame(src.width, src.height));

    let mut a: Vec<String> = ["-hide_banner", "-nostdin", "-y", "-progress", "pipe:1", "-nostats", "-loglevel", "error"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut push = |v: &[&str]| a.extend(v.iter().map(|s| s.to_string()));

    let Some(c) = crop else {
        push(&["-ss", &ts(start), "-i", &req.input.to_string_lossy(), "-t", &ts(dur)]);
        push(&["-map", "0:v:0?", "-c:v", "copy"]);
        a.extend(audio_args(req.volumes.as_deref(), src.audio_tracks));
        a.extend(["-avoid_negative_ts", "make_zero", "-movflags", "+faststart"].map(String::from));
        a.push(output.to_string_lossy().into_owned());
        return Ok(ExportPlan { mode: "copy".into(), encoder: None, args: a, output, duration: dur });
    };

    let crop_f = format!("crop={}:{}:{}:{}", c.w, c.h, c.x, c.y);
    if let VideoEncoder::Vaapi { device } = encoder {
        push(&["-vaapi_device", device]);
    }
    push(&["-ss", &ts(start), "-i", &req.input.to_string_lossy(), "-t", &ts(dur), "-map", "0:v:0"]);
    match encoder {
        VideoEncoder::Nvenc => push(&["-vf", &crop_f, "-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "21", "-b:v", "0"]),
        VideoEncoder::Vaapi { .. } => {
            push(&["-vf", &format!("{crop_f},format=nv12,hwupload"), "-c:v", "h264_vaapi", "-qp", "21"])
        }
        VideoEncoder::Software => push(&["-vf", &crop_f, "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p"]),
    }
    a.extend(audio_args(req.volumes.as_deref(), src.audio_tracks));
    a.extend(["-movflags".into(), "+faststart".into(), output.to_string_lossy().into_owned()]);
    Ok(ExportPlan { mode: "crop".into(), encoder: Some(encoder.label()), args: a, output, duration: dur })
}

/// Encoders that actually initialise on this machine (listed ≠ working, e.g.
/// h264_nvenc is compiled in everywhere). Cached for the process lifetime.
pub fn available_encoders() -> &'static [VideoEncoder] {
    static CACHE: OnceLock<Vec<VideoEncoder>> = OnceLock::new();
    CACHE.get_or_init(probe_encoders)
}

pub fn best_encoder() -> VideoEncoder {
    available_encoders().first().cloned().unwrap_or(VideoEncoder::Software)
}

fn try_encode(pre: &[&str], vf: Option<&str>, codec: &str) -> bool {
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error"]).args(pre);
    c.args(["-f", "lavfi", "-i", "color=c=black:s=256x256:r=30:d=0.2"]);
    if let Some(vf) = vf {
        c.args(["-vf", vf]);
    }
    c.args(["-frames:v", "3", "-c:v", codec, "-f", "null", "-"]);
    c.stdout(Stdio::null()).stderr(Stdio::null());
    c.status().map(|s| s.success()).unwrap_or(false)
}

pub fn probe_encoders() -> Vec<VideoEncoder> {
    let mut out = vec![];
    if try_encode(&[], None, "h264_nvenc") {
        out.push(VideoEncoder::Nvenc);
    }
    if let Ok(rd) = std::fs::read_dir("/dev/dri") {
        let mut nodes: Vec<String> = rd
            .flatten()
            .map(|e| e.path().to_string_lossy().into_owned())
            .filter(|p| p.contains("renderD"))
            .collect();
        nodes.sort();
        for n in nodes {
            if try_encode(&["-vaapi_device", &n], Some("format=nv12,hwupload"), "h264_vaapi") {
                out.push(VideoEncoder::Vaapi { device: n });
                break;
            }
        }
    }
    if try_encode(&[], None, "libx264") {
        out.push(VideoEncoder::Software);
    }
    out
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub video_codec: String,
    pub audio_tracks: u32,
}

pub fn probe(path: &Path) -> anyhow::Result<MediaInfo> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration:stream=codec_type,codec_name,width,height,avg_frame_rate", "-of", "json"])
        .arg(path)
        .output()?;
    anyhow::ensure!(out.status.success(), "ffprobe failed: {}", String::from_utf8_lossy(&out.stderr));
    parse_probe(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse_probe(json: &str) -> anyhow::Result<MediaInfo> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let mut m = MediaInfo {
        duration: v["format"]["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0),
        ..Default::default()
    };
    for s in v["streams"].as_array().into_iter().flatten() {
        match s["codec_type"].as_str() {
            Some("video") if m.width == 0 => {
                m.width = s["width"].as_u64().unwrap_or(0) as u32;
                m.height = s["height"].as_u64().unwrap_or(0) as u32;
                m.video_codec = s["codec_name"].as_str().unwrap_or("").to_string();
                if let Some((n, d)) = s["avg_frame_rate"].as_str().and_then(|r| r.split_once('/')) {
                    let (n, d): (f64, f64) = (n.parse().unwrap_or(0.0), d.parse().unwrap_or(1.0));
                    if d > 0.0 {
                        m.fps = (n / d * 100.0).round() / 100.0;
                    }
                }
            }
            Some("audio") => m.audio_tracks += 1,
            _ => {}
        }
    }
    Ok(m)
}

pub fn default_output(input: &Path, cropped: bool) -> PathBuf {
    let dir = input.parent().unwrap_or(Path::new("."));
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "clip".into());
    let suffix = if cropped { "edit" } else { "trim" };
    crate::util::unique_path(dir, &format!("{stem} ({suffix})"), "mp4")
}

/// Run an export, reporting progress 0..=1. If a hardware encoder fails at
/// runtime the export is retried once with libx264.
pub fn export(req: &ExportRequest, mut on_progress: impl FnMut(f64)) -> anyhow::Result<ExportPlan> {
    let src = probe(&req.input)?;
    let output = req.output.clone().unwrap_or_else(|| default_output(&req.input, req.crop.is_some()));
    // Stream copy needs no encoder: skip the (first-call) GPU probe.
    let enc = if req.crop.is_some() { best_encoder() } else { VideoEncoder::Software };
    let p = plan(req, &src, &enc, output.clone())?;
    match run(&p, &mut on_progress) {
        Ok(()) => Ok(p),
        Err(e) if p.mode == "crop" && enc != VideoEncoder::Software => {
            log::warn!("{} failed ({e}); retrying with libx264", enc.label());
            let p = plan(req, &src, &VideoEncoder::Software, output)?;
            run(&p, &mut on_progress)?;
            Ok(p)
        }
        Err(e) => Err(e),
    }
}

fn run(p: &ExportPlan, on_progress: &mut impl FnMut(f64)) -> anyhow::Result<()> {
    log::info!("ffmpeg {}", p.args.join(" "));
    let mut child = Command::new("ffmpeg").args(&p.args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let stdout = child.stdout.take().unwrap();
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok()) {
            if p.duration > 0.0 {
                on_progress((us / 1e6 / p.duration).clamp(0.0, 1.0));
            }
        } else if line == "progress=end" {
            on_progress(1.0);
        }
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&p.output);
        anyhow::bail!("ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

/// Where the editor's per-track audio files live (wiped on startup).
pub fn audio_cache_root() -> PathBuf {
    std::env::temp_dir().join("clippy-audio")
}

fn audio_cache_dir(input: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    input.hash(&mut h);
    if let Ok(md) = input.metadata() {
        (md.len(), md.modified().ok()).hash(&mut h);
    }
    audio_cache_root().join(format!("{:016x}", h.finish()))
}

/// Split every audio track into its own `.m4a` (stream copy, no re-encode)
/// so the editor can play and mix them; `<video>` only plays track 1.
pub fn extract_tracks(input: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let n = probe(input)?.audio_tracks as usize;
    let dir = audio_cache_dir(input);
    let files: Vec<PathBuf> = (0..n).map(|i| dir.join(format!("track-{i}.m4a"))).collect();
    if n == 0 || files.iter().all(|f| f.exists()) {
        return Ok(files);
    }
    std::fs::create_dir_all(&dir)?;
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-i"]).arg(input);
    for (i, f) in files.iter().enumerate() {
        // mp4 muxer: the .m4a (ipod) muxer refuses Opus.
        c.args(["-map", &format!("0:a:{i}"), "-c", "copy", "-vn", "-f", "mp4"]).arg(f);
    }
    let out = c.output()?;
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&dir);
        anyhow::bail!("ffmpeg track split failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(files)
}

/// Drop the editor's cached tracks for a clip.
pub fn release_tracks(input: &Path) {
    let _ = std::fs::remove_dir_all(audio_cache_dir(input));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src() -> MediaInfo {
        MediaInfo { duration: 30.0, width: 1920, height: 1080, fps: 60.0, video_codec: "h264".into(), audio_tracks: 2, ..Default::default() }
    }

    fn req(crop: Option<CropRect>) -> ExportRequest {
        ExportRequest { input: "/c/in.mp4".into(), output: None, start: 5.0, end: 12.5, crop, volumes: None }
    }

    #[test]
    fn trim_only_is_stream_copy() {
        let p = plan(&req(None), &src(), &VideoEncoder::Nvenc, "/c/out.mp4".into()).unwrap();
        assert_eq!(p.mode, "copy");
        let s = p.args.join(" ");
        assert!(s.contains("-ss 5.000 -i /c/in.mp4 -t 7.500"));
        assert!(s.contains("-c:v copy -map 0:a? -c:a copy"));
        assert!((p.duration - 7.5).abs() < 1e-9);
    }

    #[test]
    fn full_frame_crop_is_still_copy() {
        let c = CropRect { x: 0, y: 0, w: 1920, h: 1080 };
        assert_eq!(plan(&req(Some(c)), &src(), &VideoEncoder::Nvenc, "o.mp4".into()).unwrap().mode, "copy");
    }

    #[test]
    fn crop_uses_hw_encoders() {
        let c = Some(CropRect { x: 657, y: 0, w: 607, h: 1080 }); // ~9:16
        let n = plan(&req(c), &src(), &VideoEncoder::Nvenc, "o.mp4".into()).unwrap().args.join(" ");
        assert!(n.contains("-vf crop=606:1080:656:0 -c:v h264_nvenc"));
        assert!(n.contains("-c:a copy"));
        let v = plan(&req(c), &src(), &VideoEncoder::Vaapi { device: "/dev/dri/renderD128".into() }, "o.mp4".into()).unwrap().args.join(" ");
        assert!(v.contains("-vaapi_device /dev/dri/renderD128 -ss"));
        assert!(v.contains("crop=606:1080:656:0,format=nv12,hwupload -c:v h264_vaapi"));
        let s = plan(&req(c), &src(), &VideoEncoder::Software, "o.mp4".into()).unwrap().args.join(" ");
        assert!(s.contains("libx264"));
    }

    #[test]
    fn crop_normalize_clamps() {
        let c = CropRect { x: 1900, y: 1000, w: 5000, h: 7 }.normalized(1920, 1080);
        assert_eq!(c, CropRect { x: 0, y: 1000, w: 1920, h: 16 });
    }

    #[test]
    fn rejects_empty_and_clamps_end() {
        let mut r = req(None);
        r.start = 10.0;
        r.end = 10.05;
        assert!(plan(&r, &src(), &VideoEncoder::Software, "o.mp4".into()).is_err());
        r.end = 99.0;
        assert!((plan(&r, &src(), &VideoEncoder::Software, "o.mp4".into()).unwrap().duration - 20.0).abs() < 1e-9);
    }

    #[test]
    fn parses_ffprobe() {
        let j = r#"{"streams":[{"codec_name":"h264","codec_type":"video","width":2560,"height":1440,"avg_frame_rate":"60/1"},{"codec_name":"opus","codec_type":"audio"},{"codec_name":"aac","codec_type":"audio"}],"format":{"duration":"30.016000"}}"#;
        let m = parse_probe(j).unwrap();
        assert_eq!((m.width, m.height, m.fps, m.audio_tracks), (2560, 1440, 60.0, 2));
        assert!((m.duration - 30.016).abs() < 1e-9);
    }

    #[test]
    fn audio_mix_args() {
        let j = |v: Vec<String>| v.join(" ");
        assert_eq!(j(audio_args(None, 3)), "-map 0:a? -c:a copy");
        assert_eq!(j(audio_args(Some(&[1.0]), 1)), "-map 0:a? -c:a copy");
        assert_eq!(j(audio_args(Some(&[0.0, 0.0]), 2)), "-an");
        let m = j(audio_args(Some(&[1.5, 0.0, 3.0]), 3));
        assert!(m.contains("[0:a:0]volume=1.500[a0];[0:a:2]volume=2.000[a2];[a0][a2]amix=inputs=2:duration=longest:normalize=0[aout]"), "{m}");
        assert!(m.ends_with("-map [aout] -c:a aac -b:a 192k -ac 2"));
    }
}
