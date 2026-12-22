// Prevents an extra console window on Windows release builds (no-op on Linux).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clippy_core::ipc;
use std::time::Duration;

const HELP: &str = "Clippy - game clipping for Linux

USAGE:
    clippy                 Start Clippy (or focus the running instance)
    clippy --hidden        Start minimized to the tray
    clippy --save-clip     Save the replay buffer of the running instance
    clippy --toggle-buffer Start/stop the replay buffer
    clippy --status        Print the running instance's status

Bind `clippy --save-clip` to a key in your desktop's shortcut settings if the
global shortcut portal is unavailable (e.g. on some wlroots compositors).";

fn remote(cmd: &str) -> ! {
    match ipc::send(&ipc::socket_path(), cmd, Duration::from_secs(20)) {
        Ok(reply) => {
            println!("{reply}");
            std::process::exit(if reply.starts_with("ok") { 0 } else { 1 })
        }
        Err(e) => {
            eprintln!("clippy: {e}");
            std::process::exit(2)
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for a in &args {
        match a.as_str() {
            "--save-clip" => remote("save-clip"),
            "--toggle-buffer" => remote("toggle-buffer"),
            "--status" => remote("status"),
            "-h" | "--help" => {
                println!("{HELP}");
                return;
            }
            _ => {}
        }
    }
    clippy_app_lib::run(args.iter().any(|a| a == "--hidden"));
}
