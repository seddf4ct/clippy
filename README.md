# Clippy

**Save your best gaming moments on Linux with one key.**

Clippy keeps recording the last few seconds of your game in the background. When something great happens, press **F8** and that moment is saved as a clip. Then trim it, crop it for TikTok or Shorts, fix the audio levels, and export.

Think Medal.tv or ShadowPlay, but for Linux.

## Features

- **Instant replay**: always keeps the last 15 seconds to 5 minutes. Press F8 to save it.
- **Almost no performance cost**: your GPU does the recording (NVIDIA, AMD or Intel).
- **Knows your games**: Steam, Proton/Wine, Lutris and native games are detected and named automatically, with cover art for Steam games. Clips are sorted by game.
- **Separate audio tracks**: game sound, your microphone and voice chat (Discord and others) are recorded separately, so you can turn your mic down or mute your friends later.
- **Simple editor**: trim, crop to 16:9, 9:16 (vertical), 1:1 or 4:5, and mix the audio tracks.
- **Fast export**: trims are instant and lossless; crops use your GPU.
- **Small on-screen popup** when recording starts and when a clip is saved. It never steals focus from your game.
- **Starts with your computer** (optional), quietly in the tray.

## Install

Clippy is made for **Debian, Ubuntu and other Debian-based distros** (Linux Mint, Pop!_OS, PikaOS...). It has been tested on **KDE Plasma (Wayland)**. GNOME, Hyprland and X11 should work too.

**1. Install the recorder and ffmpeg**

Clippy uses [GPU Screen Recorder](https://git.dec05eba.com/gpu-screen-recorder/about/) to record. The Flatpak is the easiest way to get it:

```bash
flatpak install flathub com.dec05eba.gpu_screen_recorder
```

```bash
sudo apt install ffmpeg
```

**2. Install Clippy**

Download the latest `Clippy_x.y.z_amd64.deb` from the [Releases page](../../releases/latest), then:

```bash
sudo apt install ./Clippy_*_amd64.deb
```

Open **Clippy** from your app menu.

## First start

1. **Allow screen recording.** The first time the recorder starts, your desktop asks what to share. Pick your screen and allow it to remember the choice.
2. **Confirm the F8 shortcut.** Your desktop may ask once to allow Clippy's shortcut.
3. **Start a game.** Clippy notices it and starts recording on its own. A small popup confirms it.
4. **Press F8** after something cool happens. The clip shows up in your Library.

You can also start recording by hand with the **Start** button at the bottom left.

## Editing a clip

Double-click a clip in the Library to open the editor.

- **Trim**: drag the handles on the timeline, or press `I` and `O` to set the start and end at the playhead.
- **Crop**: pick a shape on the right (Free, 16:9, 9:16, 1:1, 4:5) and drag the box.
- **Audio**: under the timeline, each track (GAME, MIC, VOICE) has a mute button **M** and a volume slider from 0 to 200%. Double-click a slider to reset it.
- **Export** (`Ctrl+E`): saves a new clip next to the original, with your audio mix as one normal stereo track that plays everywhere. The original is never changed, so you can always re-edit it.

### Keyboard shortcuts

| Key | Action |
| --- | --- |
| `Space` | Play / pause |
| `I` / `O` | Set start / end |
| `←` `→` | One frame back / forward (`Shift`: 1 second) |
| `J` / `L` | Jump 5 seconds |
| `C` | Change crop shape |
| `X` | Clear trim |
| `Ctrl+E` | Export |
| `Esc` | Back to library |

In the Library: `/` search, `Enter` open, `Del` move to trash, `Ctrl+1/2/3` switch pages.

## Settings you might want

- **Replay buffer length**: how many seconds each clip keeps (15 s to 5 min).
- **Quality, resolution, frame rate**: lower them if your clips are too big.
- **Audio tracks**: turn game, mic or voice chat on or off, and pick your microphone.
- **Save clip shortcut**: change F8 to any key.
- **Overlay position**: which corner the popup appears in.
- **Notification sounds**: a short sound when a clip saves (Chime, Shutter, Ping or your own file), and optionally when a game is detected.
- **Launch at login**: start Clippy with your computer, hidden in the tray.
- **Clips folder**: where clips are saved (default `~/Videos/Clippy`).

## Troubleshooting

**F8 does nothing.**
Your desktop may not support app shortcuts. Add a custom shortcut in your desktop's keyboard settings that runs:

```bash
clippy --save-clip
```

**"gpu-screen-recorder is not installed".**
Install it (see Install above), then restart Clippy. Settings → System shows what Clippy found.

**The voice track is silent.**
Voice chat is only recorded while Discord (or another supported app) is actually playing sound during the clip. Supported apps: Discord, Vesktop, WebCord, ArmCord, TeamSpeak, Mumble.

**The popup is a normal notification instead of a pill (GNOME).**
GNOME doesn't allow apps to draw popups over games, so Clippy uses a desktop notification there.

**Where are my clips?**
In `~/Videos/Clippy/<Game name>/`. Deleted clips go to your Trash, so you can restore them.

## Command line

```
clippy                  open Clippy
clippy --hidden         start in the tray
clippy --save-clip      save a clip (bind this to a key if F8 doesn't work)
clippy --toggle-buffer  start or stop recording
clippy --status         show what the running Clippy is doing
```

## Uninstall

```bash
sudo apt remove clippy
```

Your clips stay in `~/Videos/Clippy`. Settings are in `~/.config/clippy`.

---

## For developers

<details>
<summary>Building from source and how Clippy works</summary>

Clippy is built with [Tauri v2](https://tauri.app) (Rust) and React/TypeScript.

### Build

Build dependencies (Debian/Ubuntu):

```bash
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libayatana-appindicator3-dev librsvg2-dev libgtk-layer-shell-dev libssl-dev
```

```bash
npm install
npm run tauri dev                      # run with hot-reload UI
npm run tauri build -- --bundles deb   # .deb in target/release/bundle/deb
cargo test --workspace
```

`npm run dev` alone serves the UI in a normal browser with a fake backend and sample clips in `dev-mock/`, for design work.

### Layout

```
crates/clippy-core/      Core logic, no GUI dependencies
  src/watcher.rs         /proc scanner for game start/exit
  src/games.rs           Game detection (database, Proton/Wine .exe, SteamAppId, Lutris)
  src/steam.rs           Steam names and cover art
  src/recorder.rs        gpu-screen-recorder replay buffer and audio tracks
  src/trim.rs            ffmpeg export, track split and audio mix
  src/library.rs         Clip files, .clippy.json sidecars, thumbnails
  src/media_server.rs    Loopback HTTP server for editor playback
  src/autostart.rs       Launch at login
  src/sound.rs           Notification sounds (pw-play / paplay)
  src/hotkeys.rs         GlobalShortcuts portal
  src/ipc.rs             Unix socket for `clippy --save-clip`
src-tauri/               Tauri app: overlay, tray, hotkey fallbacks, commands
src/                     React UI (Library, Editor, Games, Settings)
src/overlay/             Overlay popup UI
```

### How it works

- **Capture**: `gpu-screen-recorder -r <secs>` keeps the encoded replay in RAM. Wayland uses the ScreenCast portal, X11 uses `-w screen`. Each audio source is its own `-a` flag, so each becomes its own track: game (`app-inverse:` all apps except voice chat and Clippy), mic, and voice (`app:` Discord and others). SIGUSR1 saves the buffer.
- **Detection**: every 2 s, reads `/proc/<pid>/{comm,cmdline,exe,environ}` for your processes, looking through Wine, Proton, gamescope and Steam runtime wrappers to the real game.
- **Overlay**: a gtk-layer-shell surface on KDE and wlroots (namespace `notification`, so KWin and tiling scripts leave it alone), a click-through window on X11, a desktop notification on GNOME.
- **Editor playback**: WebKitGTK can't stream `asset://` video and `<video>` only plays the first audio track, so clips are served over a loopback HTTP server and each audio track is split (stream copy) and played through its own gain node, synced to the video.
- **Export**: trims use `-c copy`; crops encode with NVENC, VAAPI or libx264, whichever works. The mixer levels are baked with `volume` + `amix` into one AAC stereo track.

Config: `~/.config/clippy/config.json`. `CLIPPY_NO_PORTAL=1` skips the shortcuts portal.

</details>

## License

[MIT](LICENSE)
