// Browser-only stand-in for the Rust backend so the UI can be developed and
// reviewed with `npm run dev` outside Tauri. Never loaded inside the app.
import type { Clip, Config, Deps, GameEntry, RunningProc, Snapshot, ExportRequest, ExportResult } from "./types";

const listeners = new Map<string, Set<(p: unknown) => void>>();
function emit(event: string, payload: unknown) {
  listeners.get(event)?.forEach((cb) => cb(payload));
}
export function mockListen(event: string, cb: (p: unknown) => void) {
  if (!listeners.has(event)) listeners.set(event, new Set());
  listeners.get(event)!.add(cb);
  return () => listeners.get(event)!.delete(cb);
}

const now = Date.now();
let config: Config = {
  hotkey: "F8", bufferSecs: 30, fps: 60, resolution: "native", quality: "very_high", bitrateKbps: null,
  codec: "auto", captureSystemAudio: true, captureMic: true, captureVoice: true, micDevice: "", clipsDir: "/home/user/Videos/Clippy",
  overlayEnabled: true, overlayCorner: "top-right", soundOnSave: true, soundOnGame: false, sound: "chime", soundFile: "", soundVolume: 70, autoStart: true,
  customGames: [{ name: "Outer Rim Racing", executable: "orr-linux.x86_64" }], pollIntervalMs: 2000,
};

let launchAtLogin = false;
const media = (duration: number, w = 1920, h = 1080) => ({ duration, width: w, height: h, fps: 60, videoCodec: "h264", audioTracks: 3 });
const mk = (i: number, game: string, gameId: string, appid: number | null, title: string, ageMin: number, dur: number, size: number, video: string): Clip => ({
  path: `/mock/${video}?c=${i}`, fileName: `${title}.mp4`, title, sizeBytes: size,
  meta: { gameId, gameName: game, steamAppId: appid, cover: null, createdAt: now - ageMin * 60_000 - i, title: null, origin: "replay", media: media(dur) },
});
let clips: Clip[] = [
  mk(1, "Counter-Strike 2", "counter-strike-2", 730, "Counter-Strike 2 2026-12-13 21-14-07", 4, 30.02, 61_204_112, "a.mp4"),
  mk(2, "Counter-Strike 2", "counter-strike-2", 730, "Counter-Strike 2 2026-12-13 20-58-41", 22, 30.0, 58_991_002, "b.mp4"),
  mk(3, "Elden Ring", "elden-ring", 1245620, "Elden Ring 2026-12-12 23-40-12", 60 * 22, 60.0, 121_400_551, "b.mp4"),
  mk(4, "Elden Ring", "elden-ring", 1245620, "Elden Ring 2026-12-12 23-02-55", 60 * 23, 60.0, 118_002_300, "a.mp4"),
  mk(5, "Elden Ring", "elden-ring", 1245620, "Elden Ring 2026-12-12 22-31-09", 60 * 24, 15.0, 30_811_420, "a.mp4"),
  mk(6, "Factorio", "factorio", 427520, "Factorio 2026-12-09 18-22-30", 60 * 24 * 4, 120.0, 201_993_123, "b.mp4"),
];
clips[2].meta.title = clips[2].title = "Malenia, phase two, no hit";

let recording = true;
const snapshot = (): Snapshot => ({
  config,
  recorder: { running: recording, bufferSecs: config.bufferSecs, fps: config.fps, sinceMs: recording ? now - 1000 * 60 * 14 : null, lastError: null },
  game: recording ? { id: "counter-strike-2", name: "Counter-Strike 2", steamAppId: 730, cover: null, pid: 4242, exe: "cs2", source: "database" } : null,
  hotkey: { backend: "portal", trigger: config.hotkey, error: null },
  session: "wayland", desktop: "KDE", overlayMode: "layer-shell",
});

const delay = <T,>(v: T, ms = 120) => new Promise<T>((r) => setTimeout(() => r(v), ms));

export async function mockInvoke(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
  switch (cmd) {
    case "get_state": return delay(snapshot(), 20);
    case "set_config": config = args.config as Config; emit("state", snapshot()); return delay(snapshot());
    case "list_clips": return delay([...clips].sort((a, b) => b.meta.createdAt - a.meta.createdAt));
    case "clip_thumbnail": return delay((args.path as string).replace(".mp4", ".jpg"), 60);
    case "rename_clip": {
      const c = clips.find((c) => c.path === args.path)!;
      c.meta.title = (args.title as string) || null;
      c.title = c.meta.title ?? c.fileName.replace(/\.mp4$/, "");
      return delay(c);
    }
    case "trash_clip": clips = clips.filter((c) => c.path !== args.path); return delay(undefined);
    case "reveal_clip": return delay(undefined);
    case "clip_tracks": {
      const c = clips.find((x) => x.path === args.path);
      return delay(Array.from({ length: c?.meta.media?.audioTracks ?? 0 }, () => c!.path), 120);
    }
    case "release_tracks": return delay(undefined);
    case "launch_at_login": return delay(launchAtLogin);
    case "set_launch_at_login": launchAtLogin = !!args.enabled; return delay(launchAtLogin);
    case "audio_inputs": return delay([{ name: "alsa_input.usb-Shure_MV7", label: "Shure MV7 Mono" }, { name: "alsa_input.pci-0000_0c_00.4.analog-stereo", label: "Starship/Matisse HD Audio Analog Stereo" }]);
    case "start_buffer": recording = true; emit("state", snapshot()); return delay(snapshot());
    case "stop_buffer": recording = false; emit("state", snapshot()); return delay(snapshot());
    case "save_clip": {
      const c = mk(Date.now(), "Counter-Strike 2", "counter-strike-2", 730, `Counter-Strike 2 ${new Date().toISOString().slice(0, 19).replace("T", " ").replace(/:/g, "-")}`, 0, config.bufferSecs, 60_000_000, "a.mp4");
      c.meta.createdAt = Date.now();
      clips.unshift(c);
      emit("clip-saved", c);
      return delay(c, 400);
    }
    case "export_clip": {
      const req = args.req as ExportRequest;
      for (let i = 1; i <= 10; i++) setTimeout(() => emit("export-progress", { input: req.input, progress: i / 10 }), i * 90);
      const src = clips.find((c) => c.path === req.input)!;
      const out: Clip = { ...src, title: src.title + (req.crop ? " (edit)" : " (trim)"), meta: { ...src.meta, origin: "export", createdAt: Date.now(), media: media(req.end - req.start, req.crop?.w ?? 1920, req.crop?.h ?? 1080) } };
      clips.unshift(out);
      const r: ExportResult = { clip: out, plan: { mode: req.crop ? "crop" : "copy", encoder: req.crop ? "NVENC (h264_nvenc)" : null, args: [], output: out.path, duration: req.end - req.start } };
      return delay(r, 1000);
    }
    case "check_deps": return delay<Deps>({
      deps: [
        { name: "ffmpeg", found: true, detail: "ffmpeg version 9.0.1", required: true, hint: "" },
        { name: "ffprobe", found: true, detail: "ffprobe version 9.0.1", required: true, hint: "" },
        { name: "gpu-screen-recorder", found: false, detail: null, required: true, hint: "Install the distro package or `flatpak install flathub com.dec05eba.gpu_screen_recorder`." },
        { name: "xdg-desktop-portal", found: true, detail: "Wayland session, KDE", required: true, hint: "" },
      ],
      encoders: ["NVENC (h264_nvenc)", "Software (libx264)"], bestEncoder: "NVENC (h264_nvenc)",
    }, 400);
    case "list_games": return delay<GameEntry[]>([
      { name: "Counter-Strike 2", executables: ["cs2", "cs2.exe"], cmdline: [], steamAppId: 730, custom: false },
      { name: "Elden Ring", executables: ["eldenring.exe"], cmdline: [], steamAppId: 1245620, custom: false },
      { name: "Factorio", executables: ["factorio"], cmdline: [], steamAppId: 427520, custom: false },
      ...config.customGames.map((g) => ({ name: g.name, executables: [g.executable], cmdline: [], steamAppId: null, custom: true })),
    ]);
    case "running_processes": return delay<RunningProc[]>([
      { pid: 2211, name: "firefox", exe: "firefox" },
      { pid: 4242, name: "cs2", exe: "cs2" },
      { pid: 5120, name: "MyIndieGame.exe", exe: "myindiegame.exe" },
      { pid: 812, name: "obs", exe: "obs" },
    ]);
    case "preview_toast": return delay(undefined);
    case "preview_sound": return delay(undefined);
  }
  throw new Error(`mock: unknown command ${cmd}`);
}
