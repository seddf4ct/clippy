use crate::state::{self, AppState};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager};

const TRAY_ID: &str = "clippy-tray";

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Open Clippy", true, None::<&str>)?;
    let save = MenuItem::with_id(app, "save", "Save clip", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "Start replay buffer", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &save, &toggle, &PredefinedMenuItem::separator(app)?, &quit])?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(app.default_window_icon().cloned().expect("bundle icon"))
        .tooltip("Clippy")
        .menu(&menu)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "show" => state::show_main(app),
            "save" => {
                let app = app.clone();
                std::thread::spawn(move || {
                    let _ = state::save_clip(&app);
                });
            }
            "toggle" => {
                let _ = state::toggle_buffer(app);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    app.manage(TrayItems { toggle });
    Ok(())
}

struct TrayItems {
    toggle: MenuItem<tauri::Wry>,
}

pub fn refresh(app: &AppHandle) {
    let st = app.state::<AppState>();
    let running = st.recorder.lock().unwrap().is_running();
    let game = st.game.lock().unwrap().as_ref().map(|g| g.name.clone());
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.toggle.set_text(if running { "Stop replay buffer" } else { "Start replay buffer" });
    }
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let tip = match (running, game) {
            (true, Some(g)) => format!("Clippy - recording {g}"),
            (true, None) => "Clippy - replay buffer on".to_string(),
            _ => "Clippy - idle".to_string(),
        };
        let _ = tray.set_tooltip(Some(tip));
    }
}
