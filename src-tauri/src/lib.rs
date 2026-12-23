mod commands;
mod hotkey;
mod overlay;
mod state;
mod tray;

use clippy_core::{ipc, watcher, Config};
use state::AppState;
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{Emitter, Manager};

static APP: OnceLock<tauri::AppHandle> = OnceLock::new();

fn handle_ipc(cmd: &str) -> String {
    let Some(app) = APP.get() else { return "err starting".into() };
    match cmd {
        "save-clip" => match state::save_clip(app) {
            Ok(c) => format!("ok {}", c.path.display()),
            Err(e) => format!("err {e}"),
        },
        "toggle-buffer" => match state::toggle_buffer(app) {
            Ok(running) => format!("ok {}", if running { "running" } else { "stopped" }),
            Err(e) => format!("err {e}"),
        },
        "show" => {
            let app = app.clone();
            let _ = app.clone().run_on_main_thread(move || state::show_main(&app));
            "ok".into()
        }
        "status" => {
            let s = state::snapshot(app);
            format!("ok {}", serde_json::to_string(&s).unwrap_or_default())
        }
        _ => "err unknown command".into(),
    }
}

pub fn run(start_hidden: bool) {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,clippy_core=info")).init();

    // Single instance: if another Clippy owns the socket, focus it and leave.
    let sock = ipc::socket_path();
    if let Err(e) = ipc::serve(&sock, handle_ipc) {
        log::info!("{e}; focusing running instance");
        let _ = ipc::send(&sock, "show", Duration::from_secs(2));
        return;
    }

    let config = Config::load();
    if let Err(e) = config.save() {
        log::warn!("could not write config: {e}");
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState::new(config))
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::set_config,
            commands::list_clips,
            commands::clip_thumbnail,
            commands::rename_clip,
            commands::trash_clip,
            commands::reveal_clip,
            commands::export_clip,
            commands::start_buffer,
            commands::stop_buffer,
            commands::save_clip,
            commands::check_deps,
            commands::list_games,
            commands::running_processes,
            commands::preview_toast,
            commands::preview_sound,
            commands::media_base,
            commands::clip_tracks,
            commands::release_tracks,
            commands::audio_inputs,
            commands::launch_at_login,
            commands::set_launch_at_login,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let _ = APP.set(handle.clone());
            let st = app.state::<AppState>();
            state::allow_asset_dirs(&handle);

            // Clip playback over loopback HTTP (WebKitGTK can't stream asset://).
            let h_media = handle.clone();
            let media = clippy_core::media_server::start(move |p| {
                let st = h_media.state::<AppState>();
                let root = st.library.lock().unwrap().root().canonicalize();
                let tracks = clippy_core::trim::audio_cache_root().canonicalize();
                [root, tracks].into_iter().flatten().any(|r| p.starts_with(r))
            })?;
            // Editor track splits from a previous run.
            let _ = std::fs::remove_dir_all(clippy_core::trim::audio_cache_root());
            log::info!("media server on 127.0.0.1:{}", media.port);
            app.manage(media);

            overlay::create(&handle)?;
            tray::create(&handle)?;
            hotkey::rebind(&handle);

            let interval = Duration::from_millis(st.config.lock().unwrap().poll_interval_ms);
            let h2 = handle.clone();
            let w = watcher::spawn(st.db.clone(), interval, move |ev| state::on_watch_event(&h2, ev));
            *st.watcher.lock().unwrap() = Some(w);

            if let Some(main) = app.get_webview_window("main") {
                if start_hidden {
                    let _ = main.hide();
                }
            }
            // SIGTERM / SIGINT / SIGHUP: exit through Tauri so RunEvent::Exit
            // stops the recorder cleanly (SIGINT lets it finalize).
            let h_sig = handle.clone();
            std::thread::spawn(move || {
                if let Ok(mut signals) = signal_hook::iterator::Signals::new([signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT, signal_hook::consts::SIGHUP]) {
                    if let Some(sig) = signals.forever().next() {
                        log::info!("signal {sig}: shutting down");
                        h_sig.exit(0);
                    }
                }
            });
            // Recorder health: surface crashes (e.g. portal permission denied).
            let h3 = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut last = None;
                loop {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    let s = h3.state::<AppState>().recorder.lock().unwrap().status();
                    if last.as_ref() != Some(&s) {
                        let _ = h3.emit("recorder-status", &s);
                        tray::refresh(&h3);
                        last = Some(s);
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the library keeps Clippy running in the tray.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Clippy")
        .run(|app, ev| {
            if let tauri::RunEvent::Exit = ev {
                let st = app.state::<AppState>();
                st.recorder.lock().unwrap().stop();
                let _ = std::fs::remove_file(ipc::socket_path());
            }
        });
}
