//! Save-clip shortcut: xdg-desktop-portal GlobalShortcuts first (works on
//! Wayland and on X11 desktops that ship the portal), X11 key grab second,
//! and always the `clippy --save-clip` CLI for DE/WM keybinding settings.
use crate::state::{self, AppState, HotkeyStatus};
use clippy_core::deps::SessionType;
use clippy_core::hotkeys::run_portal;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Human label for the toast badge.
pub fn display_trigger(app: &AppHandle) -> String {
    let st = app.state::<AppState>();
    let h = st.hotkey.lock().unwrap().clone();
    if h.backend == "portal" && !h.trigger.is_empty() {
        h.trigger
    } else {
        st.config.lock().unwrap().hotkey.clone()
    }
}

fn set_status(app: &AppHandle, s: HotkeyStatus) {
    *app.state::<AppState>().hotkey.lock().unwrap() = s;
    state::emit_state(app);
}

fn spawn_save(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = state::save_clip(&app);
    });
}

fn unbind_x11(app: &AppHandle) {
    if let Some(old) = app.state::<AppState>().x11_shortcut.lock().unwrap().take() {
        let _ = app.global_shortcut().unregister(old.as_str());
    }
}

fn bind_x11(app: &AppHandle, accel: &str) -> Result<(), String> {
    unbind_x11(app);
    app.global_shortcut()
        .on_shortcut(accel, |app, _sc, ev| {
            if ev.state == ShortcutState::Pressed {
                spawn_save(app);
            }
        })
        .map_err(|e| e.to_string())?;
    *app.state::<AppState>().x11_shortcut.lock().unwrap() = Some(accel.to_string());
    Ok(())
}

/// (Re)bind the shortcut from the current config.
pub fn rebind(app: &AppHandle) {
    let st = app.state::<AppState>();
    if let Some(t) = st.hotkey_task.lock().unwrap().take() {
        t.abort();
    }
    unbind_x11(app);
    let accel = st.config.lock().unwrap().hotkey.clone();
    let session = st.session;

    let app2 = app.clone();
    let skip_portal = std::env::var_os("CLIPPY_NO_PORTAL").is_some();
    let task = tauri::async_runtime::spawn(async move {
        let a_bound = app2.clone();
        let a_act = app2.clone();
        let res = if skip_portal {
            Err(anyhow::anyhow!("disabled by CLIPPY_NO_PORTAL"))
        } else {
            run_portal(
            accel.clone(),
            move |trigger| {
                let trigger = if trigger.is_empty() { accel_label(&a_bound) } else { trigger };
                set_status(&a_bound, HotkeyStatus { backend: "portal".into(), trigger, error: None });
            },
            move || spawn_save(&a_act),
            )
            .await
        };
        let err = match res {
            Ok(()) => "portal session closed".to_string(),
            Err(e) => e.to_string(),
        };
        log::warn!("GlobalShortcuts portal unavailable: {err}");
        // Fallbacks.
        let app3 = app2.clone();
        let accel2 = accel.clone();
        let _ = app2.run_on_main_thread(move || {
            if session == SessionType::X11 {
                match bind_x11(&app3, &accel2) {
                    Ok(()) => set_status(&app3, HotkeyStatus { backend: "x11".into(), trigger: accel2, error: None }),
                    Err(e) => set_status(&app3, HotkeyStatus { backend: "cli".into(), trigger: String::new(), error: Some(e) }),
                }
            } else {
                set_status(&app3, HotkeyStatus { backend: "cli".into(), trigger: String::new(), error: Some(err) });
            }
        });
    });
    *st.hotkey_task.lock().unwrap() = Some(task);
}

fn accel_label(app: &AppHandle) -> String {
    app.state::<AppState>().config.lock().unwrap().hotkey.clone()
}
