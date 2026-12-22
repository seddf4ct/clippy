//! Game watcher: scans `/proc` for the current user's processes and turns
//! sightings into debounced Started / Exited events.
use crate::games::{GameDb, GameInfo, ProcInfo, INTERESTING_ENV};
use crate::steam::SteamLibrary;
use serde::Serialize;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", content = "game", rename_all = "camelCase")]
pub enum WatchEvent {
    Started(GameInfo),
    Exited(GameInfo),
}

/// Read one `/proc/<pid>` entry. Returns None for vanished/foreign processes.
pub fn read_proc(proc_root: &Path, pid: u32) -> Option<ProcInfo> {
    let dir = proc_root.join(pid.to_string());
    let comm = std::fs::read_to_string(dir.join("comm")).ok()?.trim_end().to_string();
    let cmdline: Vec<String> = std::fs::read(dir.join("cmdline"))
        .ok()?
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    // Kernel threads have an empty cmdline.
    if cmdline.is_empty() {
        return None;
    }
    let exe = std::fs::read_link(dir.join("exe")).ok().map(|p| p.to_string_lossy().into_owned());
    let mut env = HashMap::new();
    if let Ok(raw) = std::fs::read(dir.join("environ")) {
        for kv in raw.split(|b| *b == 0) {
            let s = String::from_utf8_lossy(kv);
            if let Some((k, v)) = s.split_once('=') {
                if INTERESTING_ENV.contains(&k) {
                    env.insert(k.to_string(), v.to_string());
                }
            }
        }
    }
    Some(ProcInfo { pid, comm, exe, cmdline, env })
}

/// Field 22 of /proc/<pid>/stat: start time, used to detect PID reuse.
fn start_time(proc_root: &Path, pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?;
    // comm may contain spaces/parens; fields resume after the last ')'.
    let rest = &stat[stat.rfind(')')? + 2..];
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// Scans `/proc` and caches per-process verdicts (keyed by pid + start time),
/// so each process's files are read once, not every poll.
pub struct ProcScanner {
    proc_root: std::path::PathBuf,
    uid: u32,
    cache: HashMap<u32, (u64, Option<GameInfo>)>,
    db_generation: u64,
}

impl ProcScanner {
    pub fn new() -> Self {
        Self::with_root("/proc")
    }

    pub fn with_root(root: impl Into<std::path::PathBuf>) -> Self {
        Self {
            proc_root: root.into(),
            uid: unsafe { libc::getuid() },
            cache: HashMap::new(),
            db_generation: u64::MAX,
        }
    }

    /// One pass. Returns the best detected game (database matches beat
    /// heuristic ones; among equals the oldest process wins).
    pub fn scan(&mut self, db: &GameDb, steam: Option<&SteamLibrary>) -> Option<GameInfo> {
        if db.generation != self.db_generation {
            self.cache.clear();
            self.db_generation = db.generation;
        }
        let Ok(rd) = std::fs::read_dir(&self.proc_root) else { return None };
        let mut alive = Vec::new();
        let mut found: Vec<GameInfo> = Vec::new();
        for e in rd.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
            match e.metadata() {
                Ok(m) if m.uid() == self.uid => {}
                _ => continue,
            }
            let Some(st) = start_time(&self.proc_root, pid) else { continue };
            alive.push(pid);
            let verdict = match self.cache.get(&pid) {
                Some((t, v)) if *t == st => v.clone(),
                _ => {
                    let v = read_proc(&self.proc_root, pid).and_then(|p| db.classify(&p, steam));
                    self.cache.insert(pid, (st, v.clone()));
                    v
                }
            };
            if let Some(g) = verdict {
                found.push(g);
            }
        }
        self.cache.retain(|pid, _| alive.contains(pid));
        found.sort_by_key(|g| (rank(&g.source), g.pid));
        found.into_iter().next()
    }
}

impl Default for ProcScanner {
    fn default() -> Self {
        Self::new()
    }
}

fn rank(source: &str) -> u8 {
    match source {
        "custom" => 0,
        "database" => 1,
        "steam" => 2,
        _ => 3,
    }
}

/// Debounce raw sightings: a game must be seen `start_after` polls in a row
/// before Started, and missing `stop_after` polls in a row before Exited.
/// Prevents flapping during loading screens / launcher handoffs.
pub struct Debouncer {
    current: Option<GameInfo>,
    candidate: Option<(String, u32)>,
    missing: u32,
    start_after: u32,
    stop_after: u32,
}

impl Debouncer {
    pub fn new(start_after: u32, stop_after: u32) -> Self {
        Self { current: None, candidate: None, missing: 0, start_after: start_after.max(1), stop_after: stop_after.max(1) }
    }

    pub fn current(&self) -> Option<&GameInfo> {
        self.current.as_ref()
    }

    pub fn update(&mut self, seen: Option<GameInfo>) -> Vec<WatchEvent> {
        let mut ev = vec![];
        match (&self.current, seen) {
            (Some(cur), Some(s)) if cur.id == s.id => {
                self.missing = 0;
                self.candidate = None;
                // Keep pid fresh (game may have re-exec'd).
                self.current = Some(s);
            }
            (Some(_), seen) => {
                self.missing += 1;
                if self.missing >= self.stop_after {
                    ev.push(WatchEvent::Exited(self.current.take().unwrap()));
                    self.missing = 0;
                    self.candidate = None;
                    // A different game may already be running.
                    if let Some(s) = seen {
                        ev.extend(self.update(Some(s)));
                    }
                }
            }
            (None, Some(s)) => {
                let n = match &self.candidate {
                    Some((id, n)) if *id == s.id => n + 1,
                    _ => 1,
                };
                if n >= self.start_after {
                    self.candidate = None;
                    self.current = Some(s.clone());
                    ev.push(WatchEvent::Started(s));
                } else {
                    self.candidate = Some((s.id.clone(), n));
                }
            }
            (None, None) => self.candidate = None,
        }
        ev
    }
}

pub struct WatcherHandle {
    stop: Arc<AtomicBool>,
}

impl WatcherHandle {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for WatcherHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Spawn the polling thread. `on_event` runs on the watcher thread.
pub fn spawn(
    db: Arc<RwLock<GameDb>>,
    interval: Duration,
    on_event: impl Fn(WatchEvent) + Send + 'static,
) -> WatcherHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    std::thread::Builder::new()
        .name("clippy-watcher".into())
        .spawn(move || {
            let steam = SteamLibrary::discover();
            let mut scanner = ProcScanner::new();
            let mut deb = Debouncer::new(2, 2);
            while !stop2.load(Ordering::SeqCst) {
                let seen = {
                    let db = db.read().unwrap();
                    scanner.scan(&db, Some(&steam))
                };
                for e in deb.update(seen) {
                    log::info!("watcher: {e:?}");
                    on_event(e);
                }
                std::thread::sleep(interval);
            }
            if let Some(g) = deb.current().cloned() {
                on_event(WatchEvent::Exited(g));
            }
        })
        .expect("spawn watcher thread");
    WatcherHandle { stop }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(id: &str) -> GameInfo {
        GameInfo { id: id.into(), name: id.into(), steam_app_id: None, cover: None, pid: 1, exe: id.into(), source: "database".into() }
    }

    #[test]
    fn debounce_start_and_stop() {
        let mut d = Debouncer::new(2, 2);
        assert!(d.update(Some(g("a"))).is_empty());
        assert_eq!(d.update(Some(g("a"))), vec![WatchEvent::Started(g("a"))]);
        assert!(d.update(Some(g("a"))).is_empty());
        assert!(d.update(None).is_empty()); // one miss tolerated
        assert!(d.update(Some(g("a"))).is_empty());
        assert!(d.update(None).is_empty());
        assert_eq!(d.update(None), vec![WatchEvent::Exited(g("a"))]);
        assert!(d.current().is_none());
    }

    #[test]
    fn flicker_does_not_start() {
        let mut d = Debouncer::new(2, 2);
        assert!(d.update(Some(g("a"))).is_empty());
        assert!(d.update(None).is_empty());
        assert!(d.update(Some(g("a"))).is_empty());
        assert!(d.current().is_none());
    }

    #[test]
    fn switch_games() {
        let mut d = Debouncer::new(1, 1);
        d.update(Some(g("a")));
        assert_eq!(d.update(Some(g("b"))), vec![WatchEvent::Exited(g("a")), WatchEvent::Started(g("b"))]);
    }

    #[test]
    fn scans_fake_proc_tree() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let mk = |pid: u32, comm: &str, cmd: &[&str], env: &str| {
            let d = root.join(pid.to_string());
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("comm"), format!("{comm}\n")).unwrap();
            std::fs::write(d.join("cmdline"), cmd.join("\0") + "\0").unwrap();
            std::fs::write(d.join("environ"), env).unwrap();
            std::fs::write(d.join("stat"), format!("{pid} ({comm}) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 {} 0 0", 1000 + pid)).unwrap();
        };
        mk(10, "bash", &["/bin/bash"], "");
        mk(20, "wine64-preloade", &["Z:\\steamapps\\common\\Hades II\\Hades2.exe"], "SteamAppId=1145350\0");
        mk(30, "factorio", &["/opt/factorio/bin/x64/factorio"], "");
        let db = GameDb::builtin();
        let mut s = ProcScanner::with_root(root);
        let found = s.scan(&db, None).unwrap();
        // both are DB matches -> lowest pid wins
        assert_eq!(found.name, "Hades II");
        std::fs::remove_dir_all(root.join("20")).unwrap();
        assert_eq!(s.scan(&db, None).unwrap().name, "Factorio");
        assert_eq!(s.cache.len(), 2);
    }
}
