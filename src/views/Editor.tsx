import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { ArrowLeft, FolderOpen, Pause, Play, SkipBack, SkipForward } from "lucide-react";
import type { Clip, CropRect } from "../lib/types";
import { api, listen, mediaSrc } from "../lib/api";
import { bytes, relativeTime, resolution, timecode } from "../lib/format";
import { Timeline } from "../components/Timeline";
import { CropBox, fitAspect } from "../components/CropBox";
import { Keys } from "../components/Kbd";
import { Mixer, trackLabels, useTrackMix } from "../components/Mixer";

type Aspect = "off" | "free" | "16:9" | "9:16" | "1:1" | "4:5";
const ASPECTS: { id: Aspect; label: string; ratio: number | null }[] = [
  { id: "off", label: "Off", ratio: null },
  { id: "free", label: "Free", ratio: null },
  { id: "16:9", label: "16:9", ratio: 16 / 9 },
  { id: "9:16", label: "9:16", ratio: 9 / 16 },
  { id: "1:1", label: "1:1", ratio: 1 },
  { id: "4:5", label: "4:5", ratio: 4 / 5 },
];

let encoderLabel: Promise<string> | null = null;

interface Props {
  clip: Clip;
  onClose: () => void;
  onExported: (c: Clip) => void;
  onRenamed: (c: Clip) => void;
  notify: (t: string, k?: "info" | "error") => void;
}

export function Editor({ clip, onClose, onExported, onRenamed, notify }: Props) {
  const video = useRef<HTMLVideoElement>(null);
  const media = clip.meta.media;
  const [duration, setDuration] = useState(media?.duration ?? 0);
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [inPt, setIn] = useState(0);
  const [outPt, setOut] = useState(media?.duration ?? 0);
  const [aspect, setAspect] = useState<Aspect>("off");
  const [crop, setCrop] = useState<CropRect | null>(null);
  const [view, setView] = useState({ w: 0, h: 0 });
  const [progress, setProgress] = useState<number | null>(null);
  const [encoder, setEncoder] = useState("");
  const [title, setTitle] = useState(clip.title);
  const srcW = media?.width ?? 1920;
  const srcH = media?.height ?? 1080;
  const fps = media?.fps || 60;
  const labels = trackLabels(clip);
  const { levels, setLevels } = useTrackMix(video, clip);

  useEffect(() => setTitle(clip.title), [clip.title]);
  const [src, setSrc] = useState<string | undefined>();
  useEffect(() => {
    let alive = true;
    mediaSrc(clip.path).then((s) => alive && setSrc(s));
    return () => {
      alive = false;
    };
  }, [clip.path]);
  useEffect(() => {
    encoderLabel ??= api.checkDeps().then((d) => d.bestEncoder).catch(() => "");
    encoderLabel.then(setEncoder);
  }, []);

  // Track the rendered video size so the crop overlay maps 1:1.
  useLayoutEffect(() => {
    const v = video.current;
    if (!v) return;
    const ro = new ResizeObserver(() => setView({ w: v.clientWidth, h: v.clientHeight }));
    ro.observe(v);
    return () => ro.disconnect();
  }, []);

  // rAF clock: smoother playhead than timeupdate, and loops the selection.
  useEffect(() => {
    let raf = 0;
    const tick = () => {
      const v = video.current;
      if (v) {
        if (!v.paused && v.currentTime >= outPt) {
          v.currentTime = inPt;
        }
        setTime(v.currentTime);
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [inPt, outPt]);

  const seek = useCallback((t: number) => {
    const v = video.current;
    if (v) v.currentTime = Math.min(Math.max(t, 0), v.duration || t);
    setTime(t);
  }, []);

  const toggle = useCallback(() => {
    const v = video.current;
    if (!v) return;
    if (v.paused) {
      if (v.currentTime >= outPt - 0.02 || v.currentTime < inPt) v.currentTime = inPt;
      v.play();
    } else v.pause();
  }, [inPt, outPt]);

  const chooseAspect = useCallback(
    (a: Aspect) => {
      setAspect(a);
      if (a === "off") setCrop(null);
      else {
        const r = ASPECTS.find((x) => x.id === a)!.ratio;
        setCrop(a === "free" && crop ? crop : fitAspect(srcW, srcH, a === "free" ? null : r));
      }
    },
    [crop, srcW, srcH],
  );

  const doExport = useCallback(async () => {
    if (progress !== null) return;
    setProgress(0);
    const un = await listen<{ input: string; progress: number }>("export-progress", (p) => {
      if (p.input === clip.path) setProgress(p.progress);
    });
    try {
      const volumes = levels.length ? levels.map((l) => (l.muted ? 0 : l.vol)) : null;
      const r = await api.exportClip({ input: clip.path, start: inPt, end: outPt, crop: aspect === "off" ? null : crop, volumes });
      onExported(r.clip);
      notify(r.plan.mode === "copy" ? `Trimmed (stream copy) → ${r.clip.fileName}` : `Exported with ${r.plan.encoder} → ${r.clip.fileName}`);
    } catch (e) {
      notify(String(e), "error");
    } finally {
      un();
      setProgress(null);
    }
  }, [progress, clip.path, inPt, outPt, aspect, crop, levels, onExported, notify]);

  // Keyboard-first editing.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement)?.tagName === "INPUT") {
        if (e.key === "Escape" || e.key === "Enter") (e.target as HTMLInputElement).blur();
        return;
      }
      const v = video.current;
      const t = v?.currentTime ?? 0;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "e") {
        e.preventDefault();
        doExport();
        return;
      }
      if (mod) return;
      switch (e.key) {
        case " ": e.preventDefault(); toggle(); break;
        case "i": case "I": setIn(Math.min(t, outPt - 0.2)); break;
        case "o": case "O": setOut(Math.max(t, inPt + 0.2)); break;
        case "ArrowLeft": e.preventDefault(); v?.pause(); seek(t - (e.shiftKey ? 1 : 1 / fps)); break;
        case "ArrowRight": e.preventDefault(); v?.pause(); seek(t + (e.shiftKey ? 1 : 1 / fps)); break;
        case "j": case "J": seek(t - 5); break;
        case "l": case "L": seek(t + 5); break;
        case "Home": seek(inPt); break;
        case "End": seek(outPt); break;
        case "c": case "C": {
          const i = ASPECTS.findIndex((a) => a.id === aspect);
          chooseAspect(ASPECTS[(i + 1) % ASPECTS.length].id);
          break;
        }
        case "x": case "X": setIn(0); setOut(duration); break;
        case "Escape": onClose(); break;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [toggle, seek, inPt, outPt, fps, duration, aspect, chooseAspect, doExport, onClose]);

  const selLen = Math.max(0, outPt - inPt);
  const cropping = aspect !== "off" && crop && !(crop.x === 0 && crop.y === 0 && crop.w >= srcW - 1 && crop.h >= srcH - 1);
  const trimmed = inPt > 0.01 || outPt < duration - 0.01;
  const estSize = clip.sizeBytes * (selLen / Math.max(duration, 0.001)) * (cropping ? (crop!.w * crop!.h) / (srcW * srcH) : 1);

  const commitTitle = async () => {
    if (title.trim() === clip.title) return;
    try {
      onRenamed(await api.renameClip(clip.path, title));
    } catch (e) {
      notify(String(e), "error");
    }
  };

  return (
    <>
      <header className="topbar">
        <button className="btn btn-ghost btn-icon" onClick={onClose} title="Back to library (Esc)">
          <ArrowLeft size={15} strokeWidth={1.75} />
        </button>
        <input
          className="input"
          style={{ border: "1px solid transparent", background: "none", fontWeight: 600, fontSize: 14, flex: "1 1 320px", maxWidth: 420, minWidth: 140, paddingLeft: 4 }}
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          onBlur={commitTitle}
          aria-label="Clip title"
        />
        <span className="sub" style={{ whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis", minWidth: 0, flex: "0 1 auto" }}>{clip.meta.gameName}</span>
        <span className="spacer" style={{ flex: "1 0 8px" }} />
        <button className="btn btn-ghost btn-icon" title="Show in folder" onClick={() => api.revealClip(clip.path).catch(() => {})}>
          <FolderOpen size={15} strokeWidth={1.75} />
        </button>
        <button className="btn btn-primary" onClick={doExport} disabled={progress !== null || selLen < 0.1} title="Export to the library (Ctrl+E)">
          {progress !== null ? <span className="mono">Exporting {Math.round(progress * 100)}%</span> : "Export"}
        </button>
      </header>
      <div className="content" style={{ overflow: "hidden" }}>
        <div className="editor" style={{ ["--mixer-h" as string]: `${levels.length ? levels.length * 26 + 4 : 0}px` }}>
          <div className="stage">
            <div className="stage-inner">
              <video
                ref={video}
                src={src}
                preload="auto"
                onLoadedMetadata={(e) => {
                  const d = e.currentTarget.duration;
                  if (isFinite(d) && d > 0) {
                    setDuration(d);
                    setOut((o) => (o <= 0 || o > d ? d : o));
                  }
                }}
                onPlay={() => setPlaying(true)}
                onPause={() => setPlaying(false)}
                onClick={toggle}
              />
              {crop && aspect !== "off" && view.w > 0 && (
                <CropBox srcW={srcW} srcH={srcH} viewW={view.w} viewH={view.h} rect={crop} aspect={ASPECTS.find((a) => a.id === aspect)!.ratio} onChange={setCrop} />
              )}
            </div>
          </div>

          <div className="dock">
            {progress !== null && <div className="progress"><i style={{ width: `${progress * 100}%` }} /></div>}
            <div className="transport">
              <button className="btn btn-ghost btn-icon" onClick={() => seek(inPt)} title="Go to in point (Home)"><SkipBack size={14} strokeWidth={1.75} /></button>
              <button className="btn btn-icon" onClick={toggle} title="Play / pause (Space)">
                {playing ? <Pause size={14} strokeWidth={2} /> : <Play size={14} strokeWidth={2} />}
              </button>
              <button className="btn btn-ghost btn-icon" onClick={() => seek(outPt)} title="Go to out point (End)"><SkipForward size={14} strokeWidth={1.75} /></button>
              <span className="tc mono" style={{ marginLeft: 8 }}>{timecode(time)}</span>
              <span className="tc-dim mono">/ {timecode(duration)}</span>
              <span className="spacer" />
              <div className="inout mono">
                <span>IN <b>{timecode(inPt)}</b></span>
                <span>OUT <b>{timecode(outPt)}</b></span>
                <span>LEN <b>{timecode(selLen)}</b></span>
              </div>
            </div>
            <Timeline duration={duration} time={time} inPt={inPt} outPt={outPt} onSeek={seek} onRange={(a, b) => { setIn(a); setOut(b); }} />
            {levels.length > 0 && <Mixer labels={labels} levels={levels} onChange={setLevels} />}
          </div>

          <aside className="inspector">
            <section className="insp-section">
              <div className="insp-title">Source</div>
              <dl className="kv mono">
                <dt>Resolution</dt><dd>{resolution(srcW, srcH)}</dd>
                <dt>Frame rate</dt><dd>{fps} fps</dd>
                <dt>Codec</dt><dd>{media?.videoCodec || "?"}</dd>
                <dt>Audio</dt><dd>{media?.audioTracks ?? 0} {media?.audioTracks === 1 ? "track" : "tracks"}</dd>
                <dt>Size</dt><dd>{bytes(clip.sizeBytes)}</dd>
                <dt>Saved</dt><dd>{relativeTime(clip.meta.createdAt)}</dd>
              </dl>
            </section>
            <section className="insp-section">
              <div className="insp-title">Crop</div>
              <div className="seg seg-grid" role="group" aria-label="Crop aspect ratio">
                {ASPECTS.map((a) => (
                  <button key={a.id} aria-pressed={aspect === a.id} onClick={() => chooseAspect(a.id)}>{a.label}</button>
                ))}
              </div>
              {crop && aspect !== "off" && (
                <dl className="kv mono">
                  <dt>Output</dt><dd>{resolution(crop.w & ~1, crop.h & ~1)}</dd>
                  <dt>Offset</dt><dd>{crop.x}, {crop.y}</dd>
                </dl>
              )}
            </section>
            <section className="insp-section">
              <div className="insp-title">Export</div>
              <dl className="kv">
                <dt>Mode</dt>
                <dd>{cropping ? "Re-encode" : trimmed ? "Stream copy" : "Stream copy (full)"}</dd>
                <dt>Encoder</dt>
                <dd className="mono" style={{ fontSize: 11 }}>{cropping ? encoder || "…" : "none"}</dd>
                <dt>Length</dt>
                <dd className="mono">{timecode(selLen)}</dd>
                <dt>Est. size</dt>
                <dd className="mono">~{bytes(Math.round(estSize))}</dd>
              </dl>
              <p className="muted" style={{ margin: 0, fontSize: 12 }}>
                {cropping
                  ? "Cropping re-encodes video on the GPU. Audio tracks are copied untouched."
                  : "Trimming copies streams without re-encoding: instant and lossless. Cuts snap to the nearest keyframe."}
              </p>
            </section>
            <section className="insp-section">
              <div className="insp-title">Shortcuts</div>
              <div className="shortcuts">
                <span>Play / pause</span><Keys accel="Space" />
                <span>Set in / out</span><span className="kbd-row"><span className="kbd">I</span><span className="kbd">O</span></span>
                <span>Frame step</span><span className="kbd-row"><span className="kbd">←</span><span className="kbd">→</span></span>
                <span>Jump 5s</span><span className="kbd-row"><span className="kbd">J</span><span className="kbd">L</span></span>
                <span>Cycle crop</span><Keys accel="C" />
                <span>Clear trim</span><Keys accel="X" />
                <span>Export</span><Keys accel="Ctrl+E" />
              </div>
            </section>
          </aside>
        </div>
      </div>
    </>
  );
}
