//! On-disk clip library: `<clips_dir>/<Game Name>/<Game> <timestamp>.mp4`
//! plus a `<file>.clippy.json` sidecar with game tags and probe results.
use crate::games::GameInfo;
use crate::trim::{probe, MediaInfo};
use crate::util::{file_timestamp, now_millis, now_unix, sanitize_filename, unique_path};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const UNKNOWN_GAME: &str = "Desktop";
const INCOMING: &str = ".incoming";

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ClipMeta {
    pub game_id: String,
    pub game_name: String,
    pub steam_app_id: Option<u32>,
    pub cover: Option<String>,
    pub created_at: u64,
    pub title: Option<String>,
    /// `replay` for buffer saves, `export` for trimmer output.
    pub origin: String,
    pub media: Option<MediaInfo>,
    /// What each audio track holds, in order: `game`, `mic`, `voice`, `mix`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_labels: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub path: PathBuf,
    pub file_name: String,
    pub title: String,
    pub size_bytes: u64,
    pub meta: ClipMeta,
}

pub fn sidecar(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".clippy.json");
    PathBuf::from(s)
}

pub struct Library {
    root: PathBuf,
    thumbs: PathBuf,
}

impl Library {
    pub fn new(root: PathBuf) -> Self {
        let thumbs = dirs::cache_dir().unwrap_or_else(|| std::env::temp_dir()).join("clippy").join("thumbs");
        Self { root, thumbs }
    }

    pub fn with_thumb_dir(root: PathBuf, thumbs: PathBuf) -> Self {
        Self { root, thumbs }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where the recorder writes raw saves before they are filed.
    pub fn incoming_dir(&self) -> PathBuf {
        self.root.join(INCOMING)
    }

    pub fn thumb_dir(&self) -> &Path {
        &self.thumbs
    }

    pub fn scan(&self) -> Vec<Clip> {
        let mut out = vec![];
        let Ok(rd) = std::fs::read_dir(&self.root) else { return out };
        let mut files: Vec<PathBuf> = vec![];
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if p.is_dir() {
                if let Ok(sub) = std::fs::read_dir(&p) {
                    files.extend(sub.flatten().map(|e| e.path()));
                }
            } else {
                files.push(p);
            }
        }
        for p in files {
            if p.extension().map(|e| e.eq_ignore_ascii_case("mp4")).unwrap_or(false) {
                if let Some(c) = self.load_clip(&p) {
                    out.push(c);
                }
            }
        }
        out.sort_by(|a, b| b.meta.created_at.cmp(&a.meta.created_at));
        out
    }

    /// Load (and lazily complete) a clip's metadata.
    pub fn load_clip(&self, p: &Path) -> Option<Clip> {
        let md = p.metadata().ok()?;
        let sc = sidecar(p);
        let mut meta: ClipMeta = std::fs::read(&sc).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut dirty = false;
        if meta.game_name.is_empty() {
            // No sidecar: infer the game from the folder name.
            let folder = p.parent().filter(|d| *d != self.root).and_then(|d| d.file_name()).map(|s| s.to_string_lossy().into_owned());
            meta.game_name = folder.unwrap_or_else(|| UNKNOWN_GAME.into());
            meta.game_id = crate::games::slug(&meta.game_name);
            meta.origin = "imported".into();
            dirty = true;
        }
        if meta.created_at == 0 {
            meta.created_at = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            dirty = true;
        }
        if meta.media.is_none() {
            if let Ok(m) = probe(p) {
                meta.media = Some(m);
                dirty = true;
            }
        }
        if dirty {
            let _ = std::fs::write(&sc, serde_json::to_vec_pretty(&meta).unwrap_or_default());
        }
        let file_name = p.file_name()?.to_string_lossy().into_owned();
        let title = meta.title.clone().unwrap_or_else(|| p.file_stem().unwrap().to_string_lossy().into_owned());
        Some(Clip { path: p.to_path_buf(), file_name, title, size_bytes: md.len(), meta })
    }

    fn game_dir(&self, game_name: &str) -> PathBuf {
        self.root.join(sanitize_filename(game_name))
    }

    /// File a raw recorder save into the library and tag it.
    pub fn ingest(&self, raw: &Path, game: Option<&GameInfo>, audio_labels: Vec<String>) -> anyhow::Result<Clip> {
        let name = game.map(|g| g.name.as_str()).unwrap_or(UNKNOWN_GAME);
        let dir = self.game_dir(name);
        std::fs::create_dir_all(&dir)?;
        let dest = unique_path(&dir, &format!("{} {}", sanitize_filename(name), file_timestamp(now_unix())), "mp4");
        if std::fs::rename(raw, &dest).is_err() {
            std::fs::copy(raw, &dest)?;
            std::fs::remove_file(raw)?;
        }
        let meta = ClipMeta {
            game_id: game.map(|g| g.id.clone()).unwrap_or_else(|| crate::games::slug(UNKNOWN_GAME)),
            game_name: name.to_string(),
            steam_app_id: game.and_then(|g| g.steam_app_id),
            cover: game.and_then(|g| g.cover.clone()),
            created_at: now_millis(),
            title: None,
            origin: "replay".into(),
            media: probe(&dest).ok(),
            audio_labels,
        };
        std::fs::write(sidecar(&dest), serde_json::to_vec_pretty(&meta)?)?;
        self.load_clip(&dest).ok_or_else(|| anyhow::anyhow!("clip vanished after ingest"))
    }

    /// Tag an exported file with its parent's game metadata.
    pub fn register_export(&self, parent: &Path, output: &Path) -> anyhow::Result<Clip> {
        let mut meta: ClipMeta = std::fs::read(sidecar(parent)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        meta.created_at = now_millis();
        meta.origin = "export".into();
        meta.title = None;
        meta.media = probe(output).ok();
        // A baked mix has one track; a copy keeps the parent's tracks.
        if meta.media.as_ref().map(|m| m.audio_tracks as usize) != Some(meta.audio_labels.len()) {
            meta.audio_labels = if meta.media.as_ref().is_some_and(|m| m.audio_tracks == 1) { vec!["mix".into()] } else { vec![] };
        }
        std::fs::write(sidecar(output), serde_json::to_vec_pretty(&meta)?)?;
        self.load_clip(output).ok_or_else(|| anyhow::anyhow!("export missing"))
    }

    pub fn set_title(&self, p: &Path, title: &str) -> anyhow::Result<Clip> {
        let mut c = self.load_clip(p).ok_or_else(|| anyhow::anyhow!("clip not found"))?;
        let t = title.trim();
        c.meta.title = if t.is_empty() { None } else { Some(t.chars().take(200).collect()) };
        std::fs::write(sidecar(p), serde_json::to_vec_pretty(&c.meta)?)?;
        self.load_clip(p).ok_or_else(|| anyhow::anyhow!("clip not found"))
    }

    /// Move a clip (and sidecar) to the desktop Trash.
    pub fn trash(&self, p: &Path) -> anyhow::Result<()> {
        self.ensure_inside(p)?;
        crate::trash::move_to_trash(p)?;
        let sc = sidecar(p);
        if sc.exists() {
            let _ = std::fs::remove_file(sc);
        }
        Ok(())
    }

    pub fn ensure_inside(&self, p: &Path) -> anyhow::Result<()> {
        let root = self.root.canonicalize()?;
        let real = p.canonicalize()?;
        anyhow::ensure!(real.starts_with(&root), "path is outside the clip library");
        Ok(())
    }

    /// JPEG thumbnail, generated once per (path, size, mtime).
    pub fn thumbnail(&self, p: &Path) -> anyhow::Result<PathBuf> {
        let md = p.metadata()?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        p.hash(&mut h);
        md.len().hash(&mut h);
        md.modified().ok().hash(&mut h);
        let out = self.thumbs.join(format!("{:016x}.jpg", h.finish()));
        if out.exists() {
            return Ok(out);
        }
        std::fs::create_dir_all(&self.thumbs)?;
        let dur = probe(p).map(|m| m.duration).unwrap_or(0.0);
        let at = if dur > 4.0 { dur * 0.33 } else { 0.0 };
        let ok = Command::new("ffmpeg")
            .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-ss", &format!("{at:.2}"), "-i"])
            .arg(p)
            .args(["-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "4"])
            .arg(&out)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?
            .success();
        anyhow::ensure!(ok && out.exists(), "thumbnail failed");
        Ok(out)
    }
}
