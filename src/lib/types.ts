export type Resolution = "native" | "p1440" | "p1080" | "p720";
export type Quality = "medium" | "high" | "very_high" | "ultra";
export type Corner = "top-left" | "top-right" | "bottom-left" | "bottom-right";

export type Sound = "chime" | "shutter" | "ping" | "custom";

export interface CustomGame {
  name: string;
  executable: string;
}

export interface Config {
  hotkey: string;
  bufferSecs: number;
  fps: number;
  resolution: Resolution;
  quality: Quality;
  bitrateKbps: number | null;
  codec: "auto" | "h264" | "hevc" | "av1";
  captureSystemAudio: boolean;
  captureMic: boolean;
  captureVoice: boolean;
  micDevice: string;
  clipsDir: string;
  overlayEnabled: boolean;
  overlayCorner: Corner;
  soundOnSave: boolean;
  soundOnGame: boolean;
  sound: Sound;
  soundFile: string;
  /** Percent, 0-100. */
  soundVolume: number;
  autoStart: boolean;
  customGames: CustomGame[];
  pollIntervalMs: number;
}

export interface GameInfo {
  id: string;
  name: string;
  steamAppId: number | null;
  cover: string | null;
  pid: number;
  exe: string;
  source: "database" | "custom" | "steam" | "lutris";
}

export interface RecorderStatus {
  running: boolean;
  bufferSecs: number;
  fps: number;
  sinceMs: number | null;
  lastError: string | null;
}

export interface HotkeyStatus {
  backend: "portal" | "x11" | "cli" | "";
  trigger: string;
  error: string | null;
}

export interface Snapshot {
  config: Config;
  recorder: RecorderStatus;
  game: GameInfo | null;
  hotkey: HotkeyStatus;
  session: "wayland" | "x11" | "unknown";
  desktop: string;
  overlayMode: "layer-shell" | "window" | "notification";
}

export interface MediaInfo {
  duration: number;
  width: number;
  height: number;
  fps: number;
  videoCodec: string;
  audioTracks: number;
}

export interface ClipMeta {
  gameId: string;
  gameName: string;
  steamAppId: number | null;
  cover: string | null;
  createdAt: number;
  title: string | null;
  origin: "replay" | "export" | "imported";
  media: MediaInfo | null;
  /** Per audio track: game | mic | voice | mix. Missing on older clips. */
  audioLabels?: string[];
}

export interface Clip {
  path: string;
  fileName: string;
  title: string;
  sizeBytes: number;
  meta: ClipMeta;
}

export interface CropRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ExportRequest {
  input: string;
  output?: string | null;
  start: number;
  end: number;
  crop: CropRect | null;
  /** Per-track gain, 0 = muted. Bakes one mixed track. */
  volumes?: number[] | null;
}

export interface AudioDevice {
  name: string;
  label: string;
}

export interface ExportResult {
  clip: Clip;
  plan: { mode: "copy" | "crop"; encoder: string | null; args: string[]; output: string; duration: number };
}

export interface DepStatus {
  name: string;
  found: boolean;
  detail: string | null;
  required: boolean;
  hint: string;
}

export interface Deps {
  deps: DepStatus[];
  encoders: string[];
  bestEncoder: string;
}

export interface GameEntry {
  name: string;
  executables: string[];
  cmdline: string[];
  steamAppId: number | null;
  custom: boolean;
}

export interface RunningProc {
  pid: number;
  name: string;
  exe: string;
}

export interface Toast {
  id: number;
  kind: "active" | "saved" | "error";
  title: string;
  detail: string | null;
  badge: string | null;
  durationMs: number;
  corner: Corner;
}
