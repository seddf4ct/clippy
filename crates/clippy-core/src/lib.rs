//! clippy-core: everything in Clippy that does not need a GUI toolkit.
//!
//! * [`watcher`]  – polls `/proc` and matches processes against the game DB
//! * [`recorder`] – drives `gpu-screen-recorder` in replay (ring-buffer) mode
//! * [`trim`]     – FFmpeg trim / crop export with encoder probing
//! * [`library`]  – on-disk clip library with sidecar metadata + thumbnails
//! * [`hotkeys`]  – xdg-desktop-portal GlobalShortcuts session
//! * [`ipc`]      – unix socket used by `clippy --save-clip`

pub mod autostart;
pub mod config;
pub mod deps;
pub mod games;
pub mod hotkeys;
pub mod ipc;
pub mod library;
pub mod media_server;
pub mod recorder;
pub mod sound;
pub mod steam;
pub mod trash;
pub mod util;
pub mod trim;
pub mod watcher;

pub use config::Config;
pub use games::{GameDb, GameInfo};
