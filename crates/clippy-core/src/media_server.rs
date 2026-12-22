//! Loopback HTTP server that streams clip files to the webview's <video>.
//!
//! WebKitGTK plays media through GStreamer, which can't read Tauri's custom
//! `asset://` scheme reliably (black video). Plain HTTP with Range support
//! works everywhere. Bound to 127.0.0.1, every request needs a random
//! token, and only files the `allow` callback accepts (the clip library) are
//! served.
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct MediaServer {
    pub port: u16,
    pub token: String,
}

impl MediaServer {
    /// `http://127.0.0.1:PORT/media?t=TOKEN&p=` — append a percent-encoded path.
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/media?t={}&p=", self.port, self.token)
    }

    pub fn url_for(&self, path: &Path) -> String {
        format!("{}{}", self.base_url(), percent_encode(&path.to_string_lossy()))
    }
}

fn random_token() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut b);
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse `bytes=START-END` / `bytes=START-` / `bytes=-SUFFIX`.
pub fn parse_range(h: &str, len: u64) -> Option<(u64, u64)> {
    let spec = h.trim().strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    if len == 0 {
        return None;
    }
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        (len.saturating_sub(n), len - 1)
    } else {
        let s: u64 = a.parse().ok()?;
        let e: u64 = if b.is_empty() { len - 1 } else { b.parse::<u64>().ok()?.min(len - 1) };
        (s, e)
    };
    (start <= end && start < len).then_some((start, end))
}

pub fn start(allow: impl Fn(&Path) -> bool + Send + Sync + 'static) -> std::io::Result<MediaServer> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let token = random_token();
    let allow = Arc::new(allow);
    let tok = token.clone();
    std::thread::Builder::new().name("clippy-media".into()).spawn(move || {
        for conn in listener.incoming().flatten() {
            let allow = allow.clone();
            let tok = tok.clone();
            std::thread::spawn(move || {
                if let Err(e) = handle(conn, &tok, &*allow) {
                    log::debug!("media server: {e}");
                }
            });
        }
    })?;
    Ok(MediaServer { port, token })
}

fn respond(s: &mut TcpStream, status: &str) -> std::io::Result<()> {
    write!(s, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

fn handle(mut conn: TcpStream, token: &str, allow: &dyn Fn(&Path) -> bool) -> std::io::Result<()> {
    conn.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    let mut reader = BufReader::new(conn.try_clone()?);
    // A connection may carry several requests (keep-alive); serve them in turn.
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let mut parts = line.split_whitespace();
        let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let mut range = None;
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h)? == 0 || h == "\r\n" || h == "\n" {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                if k.eq_ignore_ascii_case("range") {
                    range = Some(v.trim().to_string());
                }
            }
        }
        if method != "GET" && method != "HEAD" {
            return respond(&mut conn, "405 Method Not Allowed");
        }
        let Some(query) = target.strip_prefix("/media?") else { return respond(&mut conn, "404 Not Found") };
        let mut t = None;
        let mut p = None;
        for kv in query.split('&') {
            match kv.split_once('=') {
                Some(("t", v)) => t = Some(v),
                Some(("p", v)) => p = Some(percent_decode(v)),
                _ => {}
            }
        }
        if t != Some(token) {
            return respond(&mut conn, "403 Forbidden");
        }
        let Some(path) = p.map(PathBuf::from) else { return respond(&mut conn, "400 Bad Request") };
        let Ok(real) = path.canonicalize() else { return respond(&mut conn, "404 Not Found") };
        if !allow(&real) {
            return respond(&mut conn, "403 Forbidden");
        }
        let mut f = std::fs::File::open(&real)?;
        let len = f.metadata()?.len();
        let ctype = match real.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
            Some("mp4") | Some("m4v") => "video/mp4",
            Some("m4a") => "audio/mp4",
            Some("mkv") => "video/x-matroska",
            Some("jpg") | Some("jpeg") => "image/jpeg",
            _ => "application/octet-stream",
        };
        let (status, start, end) = match range.as_deref() {
            Some(r) => match parse_range(r, len) {
                Some((s, e)) => ("206 Partial Content", s, e),
                None => {
                    write!(conn, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\n\r\n")?;
                    continue;
                }
            },
            None => ("200 OK", 0, len.saturating_sub(1)),
        };
        let n = if len == 0 { 0 } else { end - start + 1 };
        let mut head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nAccept-Ranges: bytes\r\nContent-Length: {n}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\n"
        );
        if status.starts_with("206") {
            head.push_str(&format!("Content-Range: bytes {start}-{end}/{len}\r\n"));
        }
        head.push_str("\r\n");
        conn.write_all(head.as_bytes())?;
        if method == "GET" && n > 0 {
            f.seek(SeekFrom::Start(start))?;
            std::io::copy(&mut f.take(n), &mut conn)?;
        }
        conn.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn get(port: u16, target: &str, range: Option<&str>) -> (String, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let r = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
        write!(s, "GET {target} HTTP/1.1\r\nHost: x\r\n{r}Connection: close\r\n\r\n").unwrap();
        s.shutdown(std::net::Shutdown::Write).unwrap();
        let mut buf = vec![];
        s.read_to_end(&mut buf).unwrap();
        let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (String::from_utf8_lossy(&buf[..split]).into_owned(), buf[split + 4..].to_vec())
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 100), Some((0, 99)));
        assert_eq!(parse_range("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=50-500", 100), Some((50, 99)));
        assert_eq!(parse_range("bytes=200-", 100), None);
        assert_eq!(percent_decode(&percent_encode("/a b/Ü (1).mp4")), "/a b/Ü (1).mp4");
    }

    #[test]
    fn serves_ranges_with_token_and_scope() {
        let t = tempfile::tempdir().unwrap();
        let lib = t.path().join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let f = lib.join("my clip.mp4");
        std::fs::write(&f, (0..=255u8).collect::<Vec<_>>()).unwrap();
        std::fs::write(t.path().join("secret.mp4"), b"nope").unwrap();
        let root = lib.canonicalize().unwrap();
        let srv = start(move |p| p.starts_with(&root)).unwrap();

        let url = srv.url_for(&f);
        let target = &url[url.find("/media").unwrap()..];
        let (h, body) = get(srv.port, target, None);
        assert!(h.starts_with("HTTP/1.1 200") && h.contains("video/mp4"), "{h}");
        assert_eq!(body.len(), 256);

        let (h, body) = get(srv.port, target, Some("bytes=16-31"));
        assert!(h.starts_with("HTTP/1.1 206") && h.contains("Content-Range: bytes 16-31/256"), "{h}");
        assert_eq!(body, (16..=31u8).collect::<Vec<_>>());

        let bad_tok = target.replace(&srv.token, "0000");
        assert!(get(srv.port, &bad_tok, None).0.starts_with("HTTP/1.1 403"));
        let outside = srv.url_for(&t.path().join("secret.mp4"));
        assert!(get(srv.port, &outside[outside.find("/media").unwrap()..], None).0.starts_with("HTTP/1.1 403"));
        let traversal = srv.url_for(&lib.join("../secret.mp4"));
        assert!(get(srv.port, &traversal[traversal.find("/media").unwrap()..], None).0.starts_with("HTTP/1.1 403"));
    }
}
