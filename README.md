# Clippy

Game clipping for Linux, in the spirit of Medal.tv. A replay buffer runs while you play; press a key and the last N seconds land in a library grouped by game, ready to trim, crop and export.

Built with Tauri v2 (Rust) and React/TypeScript. Works on Wayland (KDE Plasma, GNOME, Hyprland/wlroots) and X11.

## Layout

```
crates/clippy-core/      Pure-Rust daemon logic. No GUI deps; fully unit-tested.
  src/watcher.rs         /proc scanner + debounced Started/Exited events
  src/games.rs           Game classifier (DB, Proton/Wine .exe, SteamAppId, Lutris)
  data/games.json        Known executables, wrapper and ignore lists
  src/steam.rs           appmanifest names, local cover-art cache
  src/recorder.rs        gpu-screen-recorder replay-buffer controller
  src/trim.rs            ffmpeg export: stream copy / NVENC / VAAPI / libx264
  src/library.rs         Clip files + .clippy.json sidecars + thumbnails
  src/hotkeys.rs         xdg-desktop-portal GlobalShortcuts (ashpd)
  src/ipc.rs             Unix socket used by `clippy --save-clip`
src-tauri/               Tauri shell
  src/overlay.rs         HUD pill: layer-shell / X11 window / notification
  src/hotkey.rs          Portal -> X11 grab -> CLI fallback chain
  src/state.rs           App state, save flow, config reconciliation
  src/commands.rs        Frontend commands
  src/tray.rs            Tray menu
src/                     React UI (Library, Editor, Games, Settings)
src/overlay/             Overlay window UI (separate entry: overlay.html)
```

## How it works

- **Capture.** `gpu-screen-recorder -r <secs>` keeps the last N seconds of encoded video in RAM, encoded on the GPU (NVENC/VAAPI), so the gaming overhead is negligible. On Wayland it captures through the ScreenCast portal (`-w portal`, permission remembered). On X11 it uses `-w screen`. Audio is split into up to three **separate tracks**, one `-a` flag each: game (`app-inverse:` every app except voice chat and Clippy), mic (`default_input` or a chosen device) and voice chat (`app:` Discord, Vesktop, WebCord, ArmCord, TeamSpeak, Mumble; silent until one plays). Track labels go in the clip's sidecar JSON. SIGUSR1 flushes the buffer. Changing length, FPS, resolution, quality or codec restarts the process, because the ring size is fixed at spawn.
- **Detection.** Every 2 s the watcher reads `/proc/<pid>/{comm,cmdline,exe,environ}` for your own processes. It caches a verdict per (pid, start time), so each process is inspected once. It looks through `wine64-preloader`, `gamescope`, `reaper`, `pressure-vessel` and similar to the real `.exe`. Matches come from `games.json`, then your custom list, then `SteamAppId` on a binary under `steamapps/common` (name taken from the appmanifest), then Lutris' `GAME_NAME`. A game must be seen 2 polls in a row to start and missing 2 in a row to stop, which avoids flapping during launcher handoffs.
- **Overlay.** On wlroots and KDE it is a gtk-layer-shell surface on the Overlay layer with keyboard interactivity off: it never takes focus and never un-fullscreens the game. On X11 it is a transparent, undecorated, unfocusable, always-on-top window. All modes are click-through. GNOME has no layer-shell, so it falls back to a transient desktop notification.
- **Hotkey.** Clippy binds through the GlobalShortcuts portal first: KDE, GNOME 48+, and Hyprland via xdg-desktop-portal-hyprland. On X11 it falls back to a key grab. `clippy --save-clip` always works and can be bound in any DE/WM.
- **Export.** Trim-only exports use `-c copy`: instant and lossless, with cuts snapping to keyframes. Cropping re-encodes with the first encoder that actually initialises on your machine (NVENC, then VAAPI, then libx264), and retries with libx264 if the hardware encoder fails mid-export. The editor splits the tracks (stream copy, cached in `/tmp/clippy-audio`) and plays them through per-track gain, synced to the video, because `<video>` only plays track 1. Export bakes the mixer levels (`volume` + `amix`) into one AAC stereo track; the original keeps all its tracks.
- **Safety.** Deleting a clip moves it to the freedesktop Trash. The recorder is spawned with `PR_SET_PDEATHSIG`, so it can never outlive Clippy, even after a crash or SIGKILL.

## Requirements

Runtime:

```bash
sudo apt install ffmpeg libwebkit2gtk-4.1-0 libgtk-layer-shell0 libayatana-appindicator3-1
```

Recorder: install `gpu-screen-recorder` from your distro, or:

```bash
flatpak install flathub com.dec05eba.gpu_screen_recorder
```

Clippy detects either one. Build dependencies (Debian/Ubuntu/PikaOS):

```bash
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libayatana-appindicator3-dev librsvg2-dev libgtk-layer-shell-dev libssl-dev
```

## Build and run

```bash
npm install
npm run tauri dev        # dev, hot-reload UI
npm run tauri build      # .deb / .rpm / AppImage in target/release/bundle
cargo test -p clippy-core
```

`npm run dev` alone serves the UI in a plain browser with a mock backend and sample clips in `dev-mock/`, for design work.

## CLI

```
clippy                 start, or focus the running instance
clippy --hidden        start in the tray
clippy --save-clip     save the replay buffer (bind this in your DE)
clippy --toggle-buffer start/stop the buffer by hand
clippy --status        JSON status of the running instance
```

`CLIPPY_NO_PORTAL=1` skips the shortcuts portal, for compositors where it misbehaves.

Config lives in `~/.config/clippy/config.json`. Clips are stored in `~/Videos/Clippy/<Game>/`.

## Editor keys

| Key | Action |
| --- | --- |
| `Space` | Play / pause (loops the selection) |
| `I` / `O` | Set in / out at the playhead |
| `←` `→` | Step one frame (`Shift`: 1 s) |
| `J` / `L` | Jump 5 s |
| `C` | Cycle crop: Off, Free, 16:9, 9:16, 1:1, 4:5 |
| `X` | Clear trim |
| `Ctrl+E` | Export |
| `Esc` | Back to library |

Library: `/` search, `Enter` open, `Del` trash, `Ctrl+1/2/3` switch views.
