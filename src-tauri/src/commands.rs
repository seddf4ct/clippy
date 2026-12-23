use crate::overlay::{self, Toast};
use crate::state::{self, AppState, Snapshot};
use clippy_core::deps::{self, DepStatus};
use clippy_core::games::{GameEntry, ProcInfo};
use clippy_core::library::Clip;
use clippy_core::trim::{self, ExportPlan, ExportRequest, VideoEncoder};
use clippy_core::Config;
use serde::Serialize;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

type R<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::command]
pub fn get_state(app: AppHandle) -> Snapshot {
    state::snapshot(&app)
}

#[tauri::command]
pub fn set_config(app: AppHandle, config: Config) -> R<Snapshot> {
    state::apply_config(&app, config)?;
    Ok(state::snapshot(&app))
}

#[tauri::command]
pub async fn list_clips(app: AppHandle) -> R<Vec<Clip>> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let lib = st.library.lock().unwrap();
        lib.scan()
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn clip_thumbnail(app: AppHandle, path: PathBuf) -> R<PathBuf> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let lib = st.library.lock().unwrap();
        lib.ensure_inside(&path).map_err(err)?;
        lib.thumbnail(&path).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn rename_clip(state: State<AppState>, path: PathBuf, title: String) -> R<Clip> {
    let lib = state.library.lock().unwrap();
    lib.ensure_inside(&path).map_err(err)?;
    lib.set_title(&path, &title).map_err(err)
}

#[tauri::command]
pub fn trash_clip(state: State<AppState>, path: PathBuf) -> R<()> {
    state.library.lock().unwrap().trash(&path).map_err(err)
}

#[tauri::command]
pub fn reveal_clip(app: AppHandle, path: PathBuf) -> R<()> {
    app.opener().reveal_item_in_dir(path).map_err(err)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub clip: Clip,
    pub plan: ExportPlan,
}

#[derive(Serialize, Clone)]
struct Progress {
    input: PathBuf,
    progress: f64,
}

#[tauri::command]
pub async fn export_clip(app: AppHandle, req: ExportRequest) -> R<ExportResult> {
    {
        let st = app.state::<AppState>();
        st.library.lock().unwrap().ensure_inside(&req.input).map_err(err)?;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let input = req.input.clone();
        let mut last = -1.0;
        let plan = trim::export(&req, |p| {
            if p - last >= 0.01 || p >= 1.0 {
                last = p;
                let _ = app.emit("export-progress", Progress { input: input.clone(), progress: p });
            }
        })
        .map_err(err)?;
        let st = app.state::<AppState>();
        let clip = st.library.lock().unwrap().register_export(&req.input, &plan.output).map_err(err)?;
        let _ = app.emit("clip-saved", &clip);
        Ok(ExportResult { clip, plan })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn start_buffer(app: AppHandle) -> R<Snapshot> {
    state::start_buffer(&app, true)?;
    Ok(state::snapshot(&app))
}

#[tauri::command]
pub fn stop_buffer(app: AppHandle) -> Snapshot {
    state::stop_buffer(&app);
    state::snapshot(&app)
}

#[tauri::command]
pub async fn save_clip(app: AppHandle) -> R<Clip> {
    tauri::async_runtime::spawn_blocking(move || state::save_clip(&app)).await.map_err(err)?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deps {
    deps: Vec<DepStatus>,
    encoders: Vec<String>,
    best_encoder: String,
}

#[tauri::command]
pub async fn check_deps() -> R<Deps> {
    tauri::async_runtime::spawn_blocking(|| {
        let encoders: Vec<VideoEncoder> = trim::available_encoders().to_vec();
        Deps {
            deps: deps::check(),
            best_encoder: trim::best_encoder().label(),
            encoders: encoders.iter().map(|e| e.label()).collect(),
        }
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub fn list_games(state: State<AppState>) -> Vec<GameEntry> {
    state.db.read().unwrap().entries().to_vec()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningProc {
    pid: u32,
    name: String,
    exe: String,
}

/// User processes, for the "add running program" picker. Wrappers filtered.
#[tauri::command]
pub fn running_processes(state: State<AppState>) -> Vec<RunningProc> {
    use std::os::unix::fs::MetadataExt;
    let uid = unsafe { libc::getuid() };
    let db = state.db.read().unwrap();
    let mut out: Vec<RunningProc> = vec![];
    let Ok(rd) = std::fs::read_dir("/proc") else { return out };
    for e in rd.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if e.metadata().map(|m| m.uid() != uid).unwrap_or(true) {
            continue;
        }
        let Some(p): Option<ProcInfo> = clippy_core::watcher::read_proc(std::path::Path::new("/proc"), pid) else { continue };
        let exe_name = p
            .cmdline
            .iter()
            .find(|a| a.to_lowercase().ends_with(".exe"))
            .map(|a| clippy_core::games::basename(a))
            .or_else(|| p.exe.as_deref().map(clippy_core::games::basename))
            .unwrap_or_else(|| p.comm.to_lowercase());
        if db.is_wrapper(&exe_name) || out.iter().any(|r| r.exe == exe_name) {
            continue;
        }
        out.push(RunningProc { pid, name: p.comm.clone(), exe: exe_name });
    }
    out.sort_by(|a, b| a.exe.cmp(&b.exe));
    out
}

/// Base URL for streaming clips to <video>; append a percent-encoded path.
#[tauri::command]
pub fn media_base(media: State<clippy_core::media_server::MediaServer>) -> String {
    media.base_url()
}

#[tauri::command]
pub fn preview_toast(app: AppHandle, kind: String) {
    let st = app.state::<AppState>();
    let cfg = st.config.lock().unwrap().clone();
    let game = st.game.lock().unwrap().as_ref().map(|g| g.name.clone()).unwrap_or_else(|| "Preview".into());
    let t = match kind.as_str() {
        "saved" => Toast::saved(cfg.buffer_secs),
        _ => Toast::active(&game, &crate::hotkey::display_trigger(&app), cfg.buffer_secs),
    };
    overlay::toast(&app, t);
}

#[tauri::command]
pub async fn preview_sound(sound: String, file: String, volume: u32) -> R<()> {
    tauri::async_runtime::spawn_blocking(move || clippy_core::sound::preview(&sound, &file, volume).map_err(err)).await.map_err(err)?
}

/// One stream-copied audio file per track, for the editor's mixer playback.
#[tauri::command]
pub async fn clip_tracks(state: State<'_, AppState>, path: PathBuf) -> R<Vec<PathBuf>> {
    state.library.lock().unwrap().ensure_inside(&path).map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || trim::extract_tracks(&path).map_err(err)).await.map_err(err)?
}

#[tauri::command]
pub fn release_tracks(path: PathBuf) {
    trim::release_tracks(&path);
}

#[tauri::command]
pub async fn audio_inputs() -> Vec<clippy_core::deps::AudioDevice> {
    tauri::async_runtime::spawn_blocking(clippy_core::deps::audio_inputs).await.unwrap_or_default()
}

#[tauri::command]
pub fn launch_at_login() -> bool {
    clippy_core::autostart::is_enabled()
}

#[tauri::command]
pub fn set_launch_at_login(enabled: bool) -> R<bool> {
    clippy_core::autostart::set(enabled).map_err(err)?;
    Ok(clippy_core::autostart::is_enabled())
}
