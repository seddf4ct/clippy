import { useEffect, useState } from "react";
import type { AudioDevice, Config, Corner, Deps, Quality, Resolution, Snapshot, Sound } from "../lib/types";
import { api, isTauri, pickDirectory, pickSoundFile } from "../lib/api";
import { bufferLabel } from "../lib/format";
import { KeybindRecorder } from "../components/KeybindRecorder";

const BUFFERS = [15, 30, 60, 120, 300];
const RESOLUTIONS: { id: Resolution; label: string }[] = [
  { id: "native", label: "Native" },
  { id: "p1440", label: "1440p" },
  { id: "p1080", label: "1080p" },
  { id: "p720", label: "720p" },
];
const QUALITIES: { id: Quality; label: string }[] = [
  { id: "medium", label: "Medium" },
  { id: "high", label: "High" },
  { id: "very_high", label: "Very high" },
  { id: "ultra", label: "Ultra" },
];
const BITRATES = [null, 8000, 15000, 25000, 40000, 60000];
const CORNERS: Corner[] = ["top-left", "top-right", "bottom-left", "bottom-right"];

interface Props {
  snap: Snapshot;
  onSave: (c: Config) => Promise<void>;
  notify: (t: string, k?: "info" | "error") => void;
}

function Switch({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return <button className="switch" role="switch" aria-checked={on} aria-label={label} onClick={() => onChange(!on)} />;
}

function Row({ label, hint, children }: { label: string; hint?: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="row">
      <div className="row-text">
        <span className="row-label">{label}</span>
        {hint && <span className="row-hint">{hint}</span>}
      </div>
      {children}
    </div>
  );
}

const SOUNDS: { id: Sound; label: string }[] = [
  { id: "chime", label: "Chime" },
  { id: "shutter", label: "Shutter" },
  { id: "ping", label: "Ping" },
  { id: "custom", label: "Custom file…" },
];

export function Settings({ snap, onSave, notify }: Props) {
  const c = snap.config;
  const set = <K extends keyof Config>(k: K, v: Config[K]) => onSave({ ...c, [k]: v });
  const [deps, setDeps] = useState<Deps | null>(null);
  const [mics, setMics] = useState<AudioDevice[]>([]);
  const [vol, setVol] = useState(c.soundVolume);
  useEffect(() => setVol(c.soundVolume), [c.soundVolume]);
  const saveVol = () => vol !== c.soundVolume && set("soundVolume", vol);
  const [atLogin, setAtLogin] = useState(false);
  useEffect(() => {
    api.audioInputs().then(setMics).catch(() => {});
    api.launchAtLogin().then(setAtLogin).catch(() => {});
  }, []);
  const order = (["game", "mic", "voice"] as const).filter((k) => ({ game: c.captureSystemAudio, mic: c.captureMic, voice: c.captureVoice })[k]);
  const tracks = Object.fromEntries(order.map((k, i) => [k, i + 1])) as Partial<Record<"game" | "mic" | "voice", number>>;
  useEffect(() => {
    api.checkDeps().then(setDeps).catch((e) => notify(String(e), "error"));
  }, [notify]);

  const restartNote = snap.recorder.running ? "Changing this restarts the replay buffer." : undefined;
  const hk = snap.hotkey;
  const hotkeyHint =
    hk.backend === "portal" ? (
      <>Bound through the desktop portal{hk.trigger ? <> as <span className="code">{hk.trigger}</span></> : null}. Your desktop may ask you to confirm a change.</>
    ) : hk.backend === "x11" ? (
      <>Grabbed globally on X11.</>
    ) : (
      <>Global shortcuts portal unavailable{hk.error ? ` (${hk.error})` : ""}. Bind <span className="code">clippy --save-clip</span> in your desktop's keyboard settings.</>
    );

  return (
    <>
      <header className="topbar">
        <h1>Settings</h1>
        <span className="sub mono">{snap.session} · {snap.desktop}</span>
      </header>
      <div className="content">
        <div className="page">
          <section className="section">
            <div className="section-head"><h2>Replay buffer</h2><p>Kept in memory, encoded on the GPU by gpu-screen-recorder.</p></div>
            <div className="rows">
              <Row label="Clip length" hint={restartNote ?? "How much history each saved clip contains."}>
                <div className="seg" role="group" aria-label="Clip length">
                  {BUFFERS.map((s) => (
                    <button key={s} aria-pressed={c.bufferSecs === s} onClick={() => set("bufferSecs", s)}>{bufferLabel(s)}</button>
                  ))}
                </div>
              </Row>
              <Row label="Frame rate">
                <div className="seg" role="group" aria-label="Frame rate">
                  {[30, 60].map((f) => (
                    <button key={f} aria-pressed={c.fps === f} onClick={() => set("fps", f)}>{f}</button>
                  ))}
                </div>
              </Row>
              <Row label="Resolution" hint="Downscale on capture. Native keeps your display resolution.">
                <div className="seg sans" role="group" aria-label="Resolution">
                  {RESOLUTIONS.map((r) => (
                    <button key={r.id} aria-pressed={c.resolution === r.id} onClick={() => set("resolution", r.id)}>{r.label}</button>
                  ))}
                </div>
              </Row>
              <Row label="Quality" hint={c.bitrateKbps ? "Constant bitrate overrides the quality preset." : "Variable bitrate, constant quality."}>
                <div style={{ display: "flex", gap: 8 }}>
                  <select className="select" value={c.quality} disabled={!!c.bitrateKbps} onChange={(e) => set("quality", e.target.value as Quality)} aria-label="Quality preset">
                    {QUALITIES.map((q) => <option key={q.id} value={q.id}>{q.label}</option>)}
                  </select>
                  <select className="select mono" value={c.bitrateKbps ?? ""} onChange={(e) => set("bitrateKbps", e.target.value ? Number(e.target.value) : null)} aria-label="Bitrate">
                    {BITRATES.map((b) => <option key={b ?? "q"} value={b ?? ""}>{b ? `${b / 1000} Mbps CBR` : "Quality (VBR)"}</option>)}
                  </select>
                </div>
              </Row>
              <Row label="Codec" hint="Auto picks the best codec your GPU encodes.">
                <div className="seg" role="group" aria-label="Codec">
                  {(["auto", "h264", "hevc", "av1"] as const).map((k) => (
                    <button key={k} aria-pressed={c.codec === k} onClick={() => set("codec", k)}>{k}</button>
                  ))}
                </div>
              </Row>
            </div>
          </section>

          <section className="section">
            <div className="section-head"><h2>Audio tracks</h2><p>Each source is saved as its own track, so you can mix them in the editor.</p></div>
            <div className="rows">
              <Row label="Game" hint={<>{c.captureVoice ? "Every app except voice chat" : "Every app"}{tracks.game ? `, track ${tracks.game}` : ""}.</>}>
                <Switch on={c.captureSystemAudio} onChange={(v) => set("captureSystemAudio", v)} label="Record game audio" />
              </Row>
              <Row label="Microphone" hint={tracks.mic ? `Track ${tracks.mic}.` : "Off."}>
                <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
                  <select className="select" style={{ maxWidth: 260 }} value={c.micDevice} disabled={!c.captureMic} onChange={(e) => set("micDevice", e.target.value)} aria-label="Microphone device">
                    <option value="">Default input</option>
                    {mics.map((m) => <option key={m.name} value={m.name}>{m.label}</option>)}
                    {c.micDevice && !mics.some((m) => m.name === c.micDevice) && <option value={c.micDevice}>{c.micDevice}</option>}
                  </select>
                  <Switch on={c.captureMic} onChange={(v) => set("captureMic", v)} label="Record microphone" />
                </div>
              </Row>
              <Row label="Voice chat" hint={<>Discord, Vesktop, WebCord, ArmCord, TeamSpeak, Mumble{tracks.voice ? `, track ${tracks.voice}` : ""}. Silent if none is running.</>}>
                <Switch on={c.captureVoice} onChange={(v) => set("captureVoice", v)} label="Record voice chat" />
              </Row>
            </div>
          </section>

          <section className="section">
            <div className="section-head"><h2>Shortcut</h2></div>
            <div className="rows">
              <Row label="Save clip" hint={hotkeyHint}>
                <KeybindRecorder value={c.hotkey} onChange={(a) => set("hotkey", a)} />
              </Row>
              <Row label="Command line" hint="Works everywhere, including compositors without the portal.">
                <span className="code">clippy --save-clip</span>
              </Row>
            </div>
          </section>

          <section className="section">
            <div className="section-head"><h2>Overlay</h2><p>A short pill when the buffer starts and when a clip is saved. It never takes focus.</p></div>
            <div className="rows">
              <Row label="Show launch overlay" hint={`Shown for 4 seconds when a game is detected. Mode: ${snap.overlayMode}.`}>
                <Switch on={c.overlayEnabled} onChange={(v) => set("overlayEnabled", v)} label="Show launch overlay" />
              </Row>
              <Row label="Position" hint={snap.overlayMode === "notification" ? "Your compositor lacks layer-shell, so a desktop notification is used and placed by the desktop." : undefined}>
                <div className="corner-pick" role="group" aria-label="Overlay corner">
                  {CORNERS.map((k) => (
                    <button key={k} aria-pressed={c.overlayCorner === k} aria-label={k} title={k.replace("-", " ")} onClick={() => set("overlayCorner", k)} />
                  ))}
                </div>
              </Row>
              <Row label="Preview">
                <div style={{ display: "flex", gap: 6 }}>
                  <button className="btn" onClick={() => api.previewToast("active")}>Launch pill</button>
                  <button className="btn" onClick={() => api.previewToast("saved")}>Saved pill</button>
                </div>
              </Row>
            </div>
          </section>

          <section className="section">
            <div className="section-head"><h2>Notification sounds</h2><p>Played on your default output. Never recorded into the game track.</p></div>
            <div className="rows">
              <Row label="Play sound when clip saves">
                <Switch on={c.soundOnSave} onChange={(v) => set("soundOnSave", v)} label="Play sound when clip saves" />
              </Row>
              <Row label="Play sound when game is detected" hint="A softer, lower cue.">
                <Switch on={c.soundOnGame} onChange={(v) => set("soundOnGame", v)} label="Play sound when game is detected" />
              </Row>
              <Row label="Clip sound" hint={c.sound === "custom" ? <span className="code">{c.soundFile}</span> : undefined}>
                <div className="seg sans" role="group" aria-label="Clip sound">
                  {SOUNDS.map((s) => (
                    <button
                      key={s.id}
                      aria-pressed={c.sound === s.id}
                      disabled={s.id === "custom" && !isTauri}
                      title={s.id === "custom" ? "Pick a .wav, .ogg or .mp3 (first 5 seconds play)" : undefined}
                      onClick={async () => {
                        if (s.id !== "custom") return set("sound", s.id);
                        const f = await pickSoundFile(c.soundFile);
                        if (f) onSave({ ...c, sound: "custom", soundFile: f });
                      }}
                    >
                      {s.label}
                    </button>
                  ))}
                </div>
              </Row>
              <Row label="Volume">
                <div style={{ display: "flex", gap: 10, alignItems: "center" }}>
                  <input
                    type="range"
                    className="mix-slider"
                    min={0}
                    max={100}
                    value={vol}
                    style={{ width: 160, ["--fill" as string]: `${vol}%` }}
                    onChange={(e) => setVol(Number(e.target.value))}
                    onPointerUp={saveVol}
                    onKeyUp={saveVol}
                    onBlur={saveVol}
                    aria-label="Notification volume"
                  />
                  <span className="mix-val mono" style={{ width: 34 }}>{vol}%</span>
                  <button className="btn" onClick={() => api.previewSound(c.sound, c.soundFile, vol).catch((e) => notify(String(e), "error"))}>Preview</button>
                </div>
              </Row>
            </div>
          </section>

          <section className="section">
            <div className="section-head"><h2>Behavior</h2></div>
            <div className="rows">
              <Row label="Launch at login" hint="Starts in the tray when you log in. Open the window from the tray icon.">
                <Switch on={atLogin} onChange={(v) => api.setLaunchAtLogin(v).then(setAtLogin).catch((e) => notify(String(e), "error"))} label="Launch at login" />
              </Row>
              <Row label="Start buffer when a game launches" hint="Stops again when the game exits, unless you started it by hand.">
                <Switch on={c.autoStart} onChange={(v) => set("autoStart", v)} label="Auto start" />
              </Row>
              <Row label="Clips folder" hint={<span className="code">{c.clipsDir}</span>}>
                <button
                  className="btn"
                  disabled={!isTauri}
                  onClick={async () => {
                    const d = await pickDirectory(c.clipsDir);
                    if (d) set("clipsDir", d);
                  }}
                >
                  Change…
                </button>
              </Row>
            </div>
          </section>


          <section className="section">
            <div className="section-head"><h2>System</h2></div>
            <div className="rows">
              {deps?.deps.map((d) => (
                <div className="row" key={d.name}>
                  <div className="row-text">
                    <span className="dep"><span className="dep-dot" data-ok={d.found} /><span className="row-label mono">{d.name}</span></span>
                    <span className="row-hint">{d.found ? d.detail : d.hint}</span>
                  </div>
                  {!d.found && d.required && <span className="tag" style={{ color: "var(--danger)" }}>Missing</span>}
                </div>
              ))}
              {deps && (
                <div className="row">
                  <div className="row-text">
                    <span className="row-label">Export encoders</span>
                    <span className="row-hint mono">{deps.encoders.join("  ·  ") || "none"}</span>
                  </div>
                </div>
              )}
              {!deps && <div className="row"><span className="muted">Checking…</span></div>}
            </div>
          </section>
        </div>
      </div>
    </>
  );
}
