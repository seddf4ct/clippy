//! `cargo run -p clippy-core --example watch` — print watcher events live.
use clippy_core::{watcher, Config, GameDb};
use std::sync::{Arc, RwLock};
use std::time::Duration;

fn main() {
    let cfg = Config::load();
    let db = Arc::new(RwLock::new(GameDb::with_custom(&cfg.custom_games)));
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(u64::MAX);
    let _h = watcher::spawn(db, Duration::from_millis(500), |e| println!("{}", serde_json::to_string(&e).unwrap()));
    std::thread::sleep(Duration::from_secs(secs.min(86_400)));
}
