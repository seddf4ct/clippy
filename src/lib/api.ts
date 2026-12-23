import type {
  AudioDevice, Clip, Config, Deps, ExportRequest, ExportResult, GameEntry, RunningProc, Snapshot, Sound,
} from "./types";

/** True inside the Tauri webview; false when the UI is opened in a plain browser. */
export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

type Unlisten = () => void;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (isTauri) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<T>(cmd, args);
  }
  const { mockInvoke } = await import("./mock");
  return mockInvoke(cmd, args) as Promise<T>;
}

export const api = {
  getState: () => call<Snapshot>("get_state"),
  setConfig: (config: Config) => call<Snapshot>("set_config", { config }),
  listClips: () => call<Clip[]>("list_clips"),
  clipThumbnail: (path: string) => call<string>("clip_thumbnail", { path }),
  renameClip: (path: string, title: string) => call<Clip>("rename_clip", { path, title }),
  trashClip: (path: string) => call<void>("trash_clip", { path }),
  revealClip: (path: string) => call<void>("reveal_clip", { path }),
  exportClip: (req: ExportRequest) => call<ExportResult>("export_clip", { req }),
  clipTracks: (path: string) => call<string[]>("clip_tracks", { path }),
  releaseTracks: (path: string) => call<void>("release_tracks", { path }),
  audioInputs: () => call<AudioDevice[]>("audio_inputs"),
  launchAtLogin: () => call<boolean>("launch_at_login"),
  setLaunchAtLogin: (enabled: boolean) => call<boolean>("set_launch_at_login", { enabled }),
  startBuffer: () => call<Snapshot>("start_buffer"),
  stopBuffer: () => call<Snapshot>("stop_buffer"),
  saveClip: () => call<Clip>("save_clip"),
  checkDeps: () => call<Deps>("check_deps"),
  listGames: () => call<GameEntry[]>("list_games"),
  runningProcesses: () => call<RunningProc[]>("running_processes"),
  previewToast: (kind: "active" | "saved") => call<void>("preview_toast", { kind }),
  previewSound: (sound: Sound, file: string, volume: number) => call<void>("preview_sound", { sound, file, volume }),
};

let mediaBase: Promise<string> | null = null;
/** URL a <video> can stream (with seeking) for a clip on disk. */
export async function mediaSrc(path: string): Promise<string> {
  if (!isTauri || /^(https?:|\/mock\/)/.test(path)) return path;
  mediaBase ??= call<string>("media_base");
  const enc = path.split("/").map(encodeURIComponent).join("/");
  return (await mediaBase) + enc;
}

export async function listen<T>(event: string, cb: (payload: T) => void): Promise<Unlisten> {
  if (isTauri) {
    const { listen } = await import("@tauri-apps/api/event");
    return listen<T>(event, (e) => cb(e.payload));
  }
  const { mockListen } = await import("./mock");
  return mockListen(event, cb as (p: unknown) => void);
}

/** Turn a local file path into something a <video>/<img> can load. */
export function fileSrc(path: string | null | undefined): string | undefined {
  if (!path) return undefined;
  if (/^(https?:|data:|\/mock\/)/.test(path)) return path;
  if (isTauri) {
    // Resolved lazily; convertFileSrc is sync once the module is loaded.
    return convert(path);
  }
  return path;
}

let convertFn: ((p: string) => string) | null = null;
if (isTauri) {
  import("@tauri-apps/api/core").then((m) => (convertFn = m.convertFileSrc));
}
function convert(p: string): string {
  return convertFn ? convertFn(p) : `http://asset.localhost/${encodeURIComponent(p)}`;
}

export async function pickDirectory(current: string): Promise<string | null> {
  if (!isTauri) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ directory: true, defaultPath: current });
  return typeof r === "string" ? r : null;
}

export async function pickSoundFile(current: string): Promise<string | null> {
  if (!isTauri) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ defaultPath: current || undefined, filters: [{ name: "Sound", extensions: ["wav", "ogg", "mp3"] }] });
  return typeof r === "string" ? r : null;
}
