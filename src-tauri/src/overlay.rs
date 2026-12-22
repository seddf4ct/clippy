//! Launch / save confirmation pill.
//!
//! Three strategies, picked once at startup:
//! * `layer-shell`  – Wayland compositors with wlr-layer-shell (KDE, Hyprland,
//!   Sway...). The pill is a layer surface on the Overlay layer with no
//!   keyboard interactivity, so fullscreen games never lose focus.
//! * `window`       – X11: transparent, undecorated, unfocusable,
//!   always-on-top window positioned in a corner.
//! * `notification` – Wayland without layer-shell (GNOME): a regular toplevel
//!   can neither position itself nor stay above a fullscreen game, so a
//!   transient desktop notification is used instead.
//! All strategies are click-through.
use crate::state::AppState;
use clippy_core::config::Corner;
use clippy_core::deps::SessionType;
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "overlay";
const WIDTH: f64 = 420.0;
const HEIGHT: f64 = 72.0;
const MARGIN: i32 = 24;
const FADE_MS: u64 = 320;

static MODE: OnceLock<&'static str> = OnceLock::new();
static SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Toast {
    pub id: u64,
    /// `active`, `saved` or `error`.
    pub kind: String,
    pub title: String,
    pub detail: Option<String>,
    pub badge: Option<String>,
    pub duration_ms: u64,
    pub corner: Corner,
}

impl Toast {
    pub fn active(game: &str, trigger: &str, buffer_secs: u32) -> Self {
        Self::new("active", format!("Clippy active \u{2022} {game}"), Some(format!("Replay {}", fmt_secs(buffer_secs))), Some(trigger.to_string()), 4000)
    }
    pub fn saved(secs: u32) -> Self {
        Self::new("saved", format!("Clip saved ({})", fmt_secs(secs)), None, None, 2000)
    }
    pub fn error(title: &str, msg: &str) -> Self {
        Self::new("error", title.into(), Some(msg.chars().take(80).collect()), None, 3000)
    }
    fn new(kind: &str, title: String, detail: Option<String>, badge: Option<String>, duration_ms: u64) -> Self {
        Self { id: 0, kind: kind.into(), title, detail, badge, duration_ms, corner: Corner::TopRight }
    }
}

pub fn fmt_secs(s: u32) -> String {
    if s >= 60 && s % 60 == 0 {
        format!("{}m", s / 60)
    } else if s >= 60 {
        format!("{}m{}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

pub fn mode(_app: &AppHandle) -> &'static str {
    MODE.get().copied().unwrap_or("window")
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let session = app.state::<AppState>().session;
    #[cfg(target_os = "linux")]
    let layer = session == SessionType::Wayland && gtk_layer_shell::is_supported();
    #[cfg(not(target_os = "linux"))]
    let layer = false;

    let mode = if layer {
        "layer-shell"
    } else if session == SessionType::Wayland {
        "notification"
    } else {
        "window"
    };
    let _ = MODE.set(mode);
    log::info!("overlay mode: {mode}");
    if mode == "notification" {
        return Ok(());
    }

    let win = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("overlay.html".into()))
        .title("Clippy overlay")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;

    #[cfg(target_os = "linux")]
    if layer {
        use gtk::prelude::*;
        use gtk_layer_shell::LayerShell;
        let gw = win.gtk_window()?;
        // Layer surfaces must be configured before the GtkWindow is realized.
        gw.hide();
        if gw.is_realized() {
            gw.unrealize();
        }
        gw.init_layer_shell();
        // KWin derives the window type from the namespace; an unknown one makes
        // it a "normal" window that tiling scripts (Krohnkite) grab and re-center.
        gw.set_namespace("notification");
        gw.set_layer(gtk_layer_shell::Layer::Overlay);
        gw.set_keyboard_interactivity(false);
        gw.set_exclusive_zone(-1);
        apply_layer_anchor(&gw, Corner::TopRight);
    }
    // Click-through is applied in `toast()` right after `show()`: the input
    // shape needs a realized GdkWindow, which a hidden window doesn't have.
    let _ = win;
    Ok(())
}

#[cfg(target_os = "linux")]
fn apply_layer_anchor(gw: &gtk::ApplicationWindow, corner: Corner) {
    use gtk_layer_shell::{Edge, LayerShell};
    let (top, left) = match corner {
        Corner::TopLeft => (true, true),
        Corner::TopRight => (true, false),
        Corner::BottomLeft => (false, true),
        Corner::BottomRight => (false, false),
    };
    gw.set_anchor(Edge::Top, top);
    gw.set_anchor(Edge::Bottom, !top);
    gw.set_anchor(Edge::Left, left);
    gw.set_anchor(Edge::Right, !left);
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        gw.set_layer_shell_margin(e, MARGIN);
    }
}

fn position_window(win: &tauri::WebviewWindow, corner: Corner) {
    let Ok(Some(mon)) = win.primary_monitor().or_else(|_| win.current_monitor()) else { return };
    let scale = mon.scale_factor();
    let (mw, mh) = (mon.size().width as i32, mon.size().height as i32);
    let (mx, my) = (mon.position().x, mon.position().y);
    let (w, h) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32);
    let m = (MARGIN as f64 * scale) as i32;
    let (x, y) = match corner {
        Corner::TopLeft => (mx + m, my + m),
        Corner::TopRight => (mx + mw - w - m, my + m),
        Corner::BottomLeft => (mx + m, my + mh - h - m),
        Corner::BottomRight => (mx + mw - w - m, my + mh - h - m),
    };
    let _ = win.set_position(PhysicalPosition::new(x, y));
}

/// Show a toast. Safe to call from any thread.
pub fn toast(app: &AppHandle, mut t: Toast) {
    let cfg = app.state::<AppState>().config.lock().unwrap().clone();
    if !cfg.overlay_enabled && t.kind == "active" {
        return;
    }
    t.corner = cfg.overlay_corner;
    t.id = SEQ.fetch_add(1, Ordering::SeqCst) + 1;

    if mode(app) == "notification" {
        let mut n = notify_rust::Notification::new();
        n.appname("Clippy").summary(&t.title).timeout(notify_rust::Timeout::Milliseconds(t.duration_ms as u32));
        if let Some(d) = t.detail.as_deref().or(t.badge.as_deref()) {
            n.body(d);
        }
        n.hint(notify_rust::Hint::Transient(true));
        std::thread::spawn(move || {
            let _ = n.show();
        });
        return;
    }

    let app2 = app.clone();
    let toast = t.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(win) = app2.get_webview_window(LABEL) else { return };
        #[cfg(target_os = "linux")]
        if mode(&app2) == "layer-shell" {
            if let Ok(gw) = win.gtk_window() {
                apply_layer_anchor(&gw, toast.corner);
            }
        }
        if mode(&app2) == "window" {
            position_window(&win, toast.corner);
        }
        let _ = win.emit("overlay:toast", &toast);
        let _ = win.show();
        let _ = win.set_ignore_cursor_events(true);
    });

    // Hide after the pill has faded, unless a newer toast replaced it.
    let app3 = app.clone();
    let id = t.id;
    let total = t.duration_ms + FADE_MS + 80;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(total)).await;
        if SEQ.load(Ordering::SeqCst) == id {
            if let Some(w) = app3.get_webview_window(LABEL) {
                let _ = w.hide();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn secs() {
        assert_eq!(super::fmt_secs(30), "30s");
        assert_eq!(super::fmt_secs(120), "2m");
        assert_eq!(super::fmt_secs(90), "1m30s");
    }
}
