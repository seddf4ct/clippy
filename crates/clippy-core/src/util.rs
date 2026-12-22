use std::path::{Path, PathBuf};

/// Local time broken down via libc (avoids a chrono dependency).
pub fn local_tm(unix_secs: i64) -> libc::tm {
    unsafe {
        let t: libc::time_t = unix_secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn now_millis() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// `2026-12-13 14-03-22` (filename safe).
pub fn file_timestamp(unix_secs: i64) -> String {
    let tm = local_tm(unix_secs);
    format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Strip characters that are awkward in file names.
pub fn sanitize_filename(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c == '/' || c == '\\' || c.is_control() || c == ':' { ' ' } else { c })
        .collect();
    let t = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_matches('.').to_string();
    if t.is_empty() { "Untitled".into() } else { t.chars().take(120).collect() }
}

/// `dir/name.ext`, or `dir/name (2).ext` ... if taken.
pub fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    p
}

/// Search PATH for an executable.
pub fn which(bin: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(bin))
        .find(|p| p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sanitize() {
        assert_eq!(sanitize_filename("Half-Life: Alyx / VR"), "Half-Life Alyx VR");
        assert_eq!(sanitize_filename("..."), "Untitled");
    }
    #[test]
    fn unique() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("a.mp4"), b"").unwrap();
        assert_eq!(unique_path(t.path(), "a", "mp4").file_name().unwrap(), "a (2).mp4");
    }
}

/// Spawn a child that is killed (SIGTERM) when Clippy exits for any reason,
/// including crashes and SIGKILL. `PR_SET_PDEATHSIG` fires when the spawning
/// *thread* exits, so every spawn goes through one thread that lives for the
/// whole process.
pub fn spawn_tied(mut cmd: std::process::Command) -> std::io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt;
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Mutex, OnceLock};
    type Req = (std::process::Command, Sender<std::io::Result<std::process::Child>>);
    static TX: OnceLock<Mutex<Sender<Req>>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = channel::<Req>();
        std::thread::Builder::new()
            .name("clippy-spawner".into())
            .spawn(move || {
                for (mut c, reply) in rx {
                    let _ = reply.send(c.spawn());
                }
            })
            .expect("spawner thread");
        Mutex::new(tx)
    });
    let parent = unsafe { libc::getpid() };
    unsafe {
        cmd.pre_exec(move || {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            // Parent already gone between fork and prctl.
            if libc::getppid() != parent {
                libc::_exit(1);
            }
            Ok(())
        });
    }
    let (rtx, rrx) = channel();
    tx.lock().unwrap().send((cmd, rtx)).map_err(|_| std::io::Error::other("spawner gone"))?;
    rrx.recv().map_err(|_| std::io::Error::other("spawner gone"))?
}

#[cfg(test)]
mod spawn_tests {
    #[test]
    fn child_outlives_spawning_thread() {
        let h = std::thread::spawn(|| {
            let mut c = std::process::Command::new("sleep");
            c.arg("5");
            super::spawn_tied(c).unwrap()
        });
        let mut child = h.join().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(child.try_wait().unwrap().is_none(), "child must survive its caller thread");
        let _ = child.kill();
        let _ = child.wait();
    }
}
