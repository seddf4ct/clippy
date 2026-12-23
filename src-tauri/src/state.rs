use crate::{hotkey, overlay, tray};
use clippy_core::deps::{session_type, SessionType};
use clippy_core::library::{Clip, Library};
use clippy_core::recorder::{Recorder, RecorderStatus};
use clippy_core::watcher::{WatchEvent, WatcherHandle};
use clippy_core::{Config, GameDb, GameInfo};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyStatus {
    /// `portal`, `x11` or `cli`.
    pub backend: String,
    /// What the desktop actually bound (portal), or our accelerator.
    pub trigger: String,
    pub error: Option<String>,
}

pub struct AppState {
    pub config: Mutex<Config>,
    pub db: Arc<RwLock<GameDb>>,
    pub recorder: Mutex<Recorder>,
    pub library: Mutex<Library>,
    pub game: Mutex<Option<GameInfo>>,
    pub hotkey: Mutex<HotkeyStatus>,
    pub hotkey_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    pub x11_shortcut: Mutex<Option<String>>,
    pub watcher: Mutex<Option<WatcherHandle>>,
    /// Buffer was started by hand: keep it running when a game exits.
    pub manual: AtomicBool,
    pub saving: AtomicBool,
    pub session: SessionType,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        let library = Library::new(config.clips_dir.clone());
        let recorder = Recorder::new(library.incoming_dir());
        Self {
            db: Arc::new(RwLock::new(GameDb::with_custom(&config.custom_games))),
            config: Mutex::new(config),
            recorder: Mutex::new(recorder),
            library: Mutex::new(library),
            game: Mutex::new(None),
            hotkey: Mutex::new(HotkeyStatus::default()),
            hotkey_task: Mutex::new(None),
            x11_shortcut: Mutex::new(None),
            watcher: Mutex::new(None),
            manual: AtomicBool::new(false),
            saving: AtomicBool::new(false),
            session: session_type(),
        }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub config: Config,
    pub recorder: RecorderStatus,
    pub game: Option<GameInfo>,
    pub hotkey: HotkeyStatus,
    pub session: SessionType,
    pub desktop: String,
    pub overlay_mode: String,
}

pub fn snapshot(app: &AppHandle) -> Snapshot {
    let st = app.state::<AppState>();
    let s = Snapshot {
        config: st.config.lock().unwrap().clone(),
        recorder: st.recorder.lock().unwrap().status(),
        game: st.game.lock().unwrap().clone(),
        hotkey: st.hotkey.lock().unwrap().clone(),
        session: st.session,
        desktop: clippy_core::deps::desktop(),
        overlay_mode: overlay::mode(app).to_string(),
    };
    s
}

pub fn emit_state(app: &AppHandle) {
    let _ = app.emit("state", snapshot(app));
    tray::refresh(app);
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn allow_asset_dirs(app: &AppHandle) {
    let st = app.state::<AppState>();
    let scope = app.asset_protocol_scope();
    let lib = st.library.lock().unwrap();
    let _ = std::fs::create_dir_all(lib.root());
    let _ = scope.allow_directory(lib.root(), true);
    let _ = scope.allow_directory(lib.thumb_dir(), true);
    if let Some(home) = dirs_home() {
        // Steam's local cover-art cache.
        for p in [".local/share/Steam/appcache", ".steam/steam/appcache", ".var/app/com.valvesoftware.Steam/.local/share/Steam/appcache"] {
            let d = home.join(p);
            if d.is_dir() {
                let _ = scope.allow_directory(d, true);
            }
        }
    }
}

fn dirs_home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(Into::into)
}

pub fn start_buffer(app: &AppHandle, manual: bool) -> Result<(), String> {
    let st = app.state::<AppState>();
    let cfg = st.config.lock().unwrap().clone();
    st.recorder.lock().unwrap().start(&cfg, st.session).map_err(|e| e.to_string())?;
    if manual {
        st.manual.store(true, Ordering::SeqCst);
    }
    emit_state(app);
    Ok(())
}

pub fn stop_buffer(app: &AppHandle) {
    let st = app.state::<AppState>();
    st.recorder.lock().unwrap().stop();
    st.manual.store(false, Ordering::SeqCst);
    emit_state(app);
}

pub fn toggle_buffer(app: &AppHandle) -> Result<bool, String> {
    let running = app.state::<AppState>().recorder.lock().unwrap().is_running();
    if running {
        stop_buffer(app);
        Ok(false)
    } else {
        start_buffer(app, true)?;
        Ok(true)
    }
}

/// Flush the ring buffer, file the clip under the current game, confirm.
pub fn save_clip(app: &AppHandle) -> Result<Clip, String> {
    let st = app.state::<AppState>();
    if st.saving.swap(true, Ordering::SeqCst) {
        return Err("a save is already in progress".into());
    }
    let result = (|| {
        let (raw, labels) = {
            let mut r = st.recorder.lock().unwrap();
            (r.save(Duration::from_secs(20)).map_err(|e| e.to_string())?, r.track_labels())
        };
        // The file is written; don't make the cue wait for ingest.
        clippy_core::sound::clip_saved(&st.config.lock().unwrap().clone());
        let game = st.game.lock().unwrap().clone();
        let clip = st.library.lock().unwrap().ingest(&raw, game.as_ref(), labels).map_err(|e| e.to_string())?;
        Ok::<_, String>(clip)
    })();
    st.saving.store(false, Ordering::SeqCst);
    match &result {
        Ok(clip) => {
            let secs = clip.meta.media.as_ref().map(|m| m.duration.round() as u32).unwrap_or_else(|| st.config.lock().unwrap().buffer_secs);
            overlay::toast(app, overlay::Toast::saved(secs));
            let _ = app.emit("clip-saved", clip);
        }
        Err(e) => {
            log::warn!("save failed: {e}");
            overlay::toast(app, overlay::Toast::error("Clip not saved", e));
        }
    }
    result
}

pub fn on_watch_event(app: &AppHandle, ev: WatchEvent) {
    let st = app.state::<AppState>();
    match &ev {
        WatchEvent::Started(g) => {
            *st.game.lock().unwrap() = Some(g.clone());
            let cfg = st.config.lock().unwrap().clone();
            clippy_core::sound::game_detected(&cfg);
            if cfg.auto_start {
                if let Err(e) = start_buffer(app, false) {
                    log::warn!("auto-start failed: {e}");
                    overlay::toast(app, overlay::Toast::error("Replay buffer did not start", &e));
                    emit_state(app);
                    return;
                }
            }
            let running = st.recorder.lock().unwrap().is_running();
            if running {
                let trigger = hotkey::display_trigger(app);
                overlay::toast(app, overlay::Toast::active(&g.name, &trigger, cfg.buffer_secs));
            }
        }
        WatchEvent::Exited(_) => {
            *st.game.lock().unwrap() = None;
            if !st.manual.load(Ordering::SeqCst) {
                st.recorder.lock().unwrap().stop();
            }
        }
    }
    let _ = app.emit("game-event", &ev);
    emit_state(app);
}

/// Apply a new config: persist, then reconcile every subsystem it touches.
pub fn apply_config(app: &AppHandle, new: Config) -> Result<(), String> {
    let new = new.sanitized();
    new.save().map_err(|e| e.to_string())?;
    let st = app.state::<AppState>();
    let old = std::mem::replace(&mut *st.config.lock().unwrap(), new.clone());

    if old.custom_games != new.custom_games {
        st.db.write().unwrap().set_custom(&new.custom_games);
    }
    if old.clips_dir != new.clips_dir {
        let lib = Library::new(new.clips_dir.clone());
        st.recorder.lock().unwrap().set_out_dir(lib.incoming_dir());
        *st.library.lock().unwrap() = lib;
        allow_asset_dirs(app);
    }
    let needs_restart = {
        let mut r = st.recorder.lock().unwrap();
        r.is_running() && (old.capture_differs(&new) || old.clips_dir != new.clips_dir)
    };
    if needs_restart {
        st.recorder.lock().unwrap().restart(&new, st.session).map_err(|e| e.to_string())?;
    }
    if old.hotkey != new.hotkey {
        hotkey::rebind(app);
    }
    emit_state(app);
    Ok(())
}
