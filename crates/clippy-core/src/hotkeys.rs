//! Global "Save clip" shortcut through the xdg-desktop-portal GlobalShortcuts
//! interface (KDE Plasma, GNOME 48+, Hyprland via xdph). X11 fallback lives
//! in the Tauri app (tauri-plugin-global-shortcut).
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;

pub const SAVE_CLIP_ID: &str = "save-clip";

/// `Ctrl+Shift+F8` -> `CTRL+SHIFT+F8` (freedesktop shortcuts spec: upper-case
/// modifiers, XKB keysym names for keys; letters are lower-case keysyms).
pub fn accelerator_to_portal(accel: &str) -> Option<String> {
    let parts: Vec<&str> = accel.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
    let (key, mods) = parts.split_last()?;
    let mut out: Vec<String> = vec![];
    for m in mods {
        out.push(
            match m.to_lowercase().as_str() {
                "ctrl" | "control" | "cmdorctrl" | "commandorcontrol" => "CTRL",
                "shift" => "SHIFT",
                "alt" | "option" => "ALT",
                "super" | "meta" | "cmd" | "command" | "logo" | "win" => "LOGO",
                _ => return None,
            }
            .to_string(),
        );
    }
    let k = match key.to_lowercase().as_str() {
        s if s.len() == 1 && s.chars().all(|c| c.is_ascii_alphanumeric()) => s.to_string(),
        s if s.starts_with('f') && s[1..].parse::<u8>().map(|n| (1..=24).contains(&n)).unwrap_or(false) => s.to_uppercase(),
        "space" => "space".into(),
        "enter" | "return" => "Return".into(),
        "tab" => "Tab".into(),
        "escape" | "esc" => "Escape".into(),
        "backspace" => "BackSpace".into(),
        "delete" => "Delete".into(),
        "insert" => "Insert".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "Prior".into(),
        "pagedown" => "Next".into(),
        "printscreen" | "print" => "Print".into(),
        "pause" => "Pause".into(),
        "scrolllock" => "Scroll_Lock".into(),
        "up" | "arrowup" => "Up".into(),
        "down" | "arrowdown" => "Down".into(),
        "left" | "arrowleft" => "Left".into(),
        "right" | "arrowright" => "Right".into(),
        s if s.starts_with("numpad") && s.len() == 7 => format!("KP_{}", &s[6..]),
        _ => return None,
    };
    out.push(k);
    Some(out.join("+"))
}

/// Bind the shortcut and forward activations. Runs until the portal session
/// ends or the task is aborted (drop the JoinHandle via `abort()` to rebind).
pub async fn run_portal(
    accel: String,
    on_bound: impl Fn(String) + Send + 'static,
    on_activate: impl Fn() + Send + 'static,
) -> anyhow::Result<()> {
    // Non-sandboxed apps must tell the portal who they are (matches the .desktop id).
    if let Ok(id) = ashpd::AppID::try_from("dev.clippy.Clippy") {
        if let Err(e) = ashpd::register_host_app(id).await {
            log::debug!("register_host_app: {e}");
        }
    }
    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let trigger = accelerator_to_portal(&accel);
    let shortcut = NewShortcut::new(SAVE_CLIP_ID, "Save the last N seconds as a clip").preferred_trigger(trigger.as_deref());
    let bound = portal.bind_shortcuts(&session, &[shortcut], None, Default::default()).await?.response()?;
    let desc = bound
        .shortcuts()
        .iter()
        .find(|s| s.id() == SAVE_CLIP_ID)
        .map(|s| s.trigger_description().to_string())
        .unwrap_or_default();
    log::info!("portal shortcut bound: {desc:?}");
    on_bound(desc);
    let mut activated = portal.receive_activated().await?;
    while let Some(a) = activated.next().await {
        if a.shortcut_id() == SAVE_CLIP_ID {
            on_activate();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::accelerator_to_portal as p;
    #[test]
    fn converts() {
        assert_eq!(p("F8").as_deref(), Some("F8"));
        assert_eq!(p("Ctrl+Shift+S").as_deref(), Some("CTRL+SHIFT+s"));
        assert_eq!(p("Alt+PageUp").as_deref(), Some("ALT+Prior"));
        assert_eq!(p("Super+Numpad5").as_deref(), Some("LOGO+KP_5"));
        assert_eq!(p("Hyper+X"), None);
        assert_eq!(p(""), None);
    }
}
