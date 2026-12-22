//! Tiny line protocol over a unix socket so `clippy --save-clip` (bound in
//! the DE's own shortcut settings) can talk to the running instance.
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn socket_path() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(d) => PathBuf::from(d).join("clippy.sock"),
        None => std::env::temp_dir().join(format!("clippy-{}.sock", unsafe { libc::getuid() })),
    }
}

/// Send one command, return the server's one-line reply.
pub fn send(path: &Path, cmd: &str, timeout: Duration) -> anyhow::Result<String> {
    let mut s = UnixStream::connect(path).map_err(|e| anyhow::anyhow!("Clippy is not running ({e})"))?;
    s.set_read_timeout(Some(timeout))?;
    s.write_all(format!("{cmd}\n").as_bytes())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line)?;
    Ok(line.trim_end().to_string())
}

/// Bind and serve on a background thread. Refuses to steal the socket from
/// a live instance.
pub fn serve(path: &Path, handler: impl Fn(&str) -> String + Send + Sync + 'static) -> anyhow::Result<()> {
    if path.exists() {
        if UnixStream::connect(path).is_ok() {
            anyhow::bail!("another Clippy instance is already running");
        }
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    let handler = std::sync::Arc::new(handler);
    std::thread::Builder::new().name("clippy-ipc".into()).spawn(move || {
        for conn in listener.incoming().flatten() {
            let h = handler.clone();
            std::thread::spawn(move || {
                let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
                let mut r = BufReader::new(&conn);
                let mut line = String::new();
                if r.read_line(&mut line).is_ok() {
                    let reply = h(line.trim());
                    let _ = (&conn).write_all(format!("{}\n", reply.replace('\n', " ")).as_bytes());
                }
            });
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("s.sock");
        super::serve(&p, |c| format!("ok {c}")).unwrap();
        assert_eq!(super::send(&p, "save-clip", std::time::Duration::from_secs(2)).unwrap(), "ok save-clip");
        assert!(super::serve(&p, |_| String::new()).is_err(), "second instance must not steal the socket");
    }
}
