//! Move files to the freedesktop.org Trash instead of deleting them.
use std::path::{Path, PathBuf};

pub fn trash_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("Trash")
}

pub fn move_to_trash(path: &Path) -> anyhow::Result<PathBuf> {
    move_to_trash_in(path, &trash_dir())
}

pub fn move_to_trash_in(path: &Path, trash: &Path) -> anyhow::Result<PathBuf> {
    let abs = path.canonicalize()?;
    let files = trash.join("files");
    let info = trash.join("info");
    std::fs::create_dir_all(&files)?;
    std::fs::create_dir_all(&info)?;
    let name = abs.file_name().ok_or_else(|| anyhow::anyhow!("no file name"))?.to_string_lossy().into_owned();
    let mut target = name.clone();
    let mut n = 1;
    while files.join(&target).exists() || info.join(format!("{target}.trashinfo")).exists() {
        n += 1;
        target = format!("{name}.{n}");
    }
    let now = unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
    };
    std::fs::write(
        info.join(format!("{target}.trashinfo")),
        format!("[Trash Info]\nPath={}\nDeletionDate={now}\n", percent_encode(&abs.to_string_lossy())),
    )?;
    let dest = files.join(&target);
    if std::fs::rename(&abs, &dest).is_err() {
        // Different filesystem: copy + remove.
        std::fs::copy(&abs, &dest)?;
        std::fs::remove_file(&abs)?;
    }
    Ok(dest)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn trashes_with_info() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("a clip.mp4");
        std::fs::write(&f, b"x").unwrap();
        let dest = super::move_to_trash_in(&f, &t.path().join("Trash")).unwrap();
        assert!(!f.exists() && dest.exists());
        let info = std::fs::read_to_string(t.path().join("Trash/info/a clip.mp4.trashinfo")).unwrap();
        assert!(info.contains("a%20clip.mp4"));
    }
}
