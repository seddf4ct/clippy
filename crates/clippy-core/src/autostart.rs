//! Launch at login via the freedesktop autostart folder
//! (`~/.config/autostart/clippy.desktop`), which KDE, GNOME and most
//! session managers honor. The file itself is the setting, so turning it off
//! in the desktop's own Autostart settings is reflected here too.
use std::path::{Path, PathBuf};

fn file() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("autostart").join("clippy.desktop"))
}

pub fn is_enabled() -> bool {
    file().is_some_and(|f| f.exists())
}

pub fn set(enabled: bool) -> anyhow::Result<()> {
    let f = file().ok_or_else(|| anyhow::anyhow!("no config directory"))?;
    if !enabled {
        return match std::fs::remove_file(&f) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(f.parent().unwrap())?;
    std::fs::write(&f, entry(&std::env::current_exe()?))?;
    Ok(())
}

/// Starts hidden in the tray; the main window opens from the tray icon.
fn entry(exe: &Path) -> String {
    let exe = exe.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "[Desktop Entry]\nType=Application\nName=Clippy\nComment=Game clipping for Linux\nExec=\"{exe}\" --hidden\nIcon=clippy\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

#[test]
fn entry_quotes_exec() {
    let e = entry(Path::new("/opt/My Apps/clippy"));
    assert!(e.contains("Exec=\"/opt/My Apps/clippy\" --hidden\n"), "{e}");
}
