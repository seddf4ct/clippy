import { useEffect, useRef, useState, type RefObject } from "react";
import type { Clip } from "../lib/types";
import { api, mediaSrc } from "../lib/api";

export interface Level {
  vol: number; // 0..2
  muted: boolean;
}

const DEFAULT_LABELS = ["game", "mic", "voice"];
const DRIFT = 0.04; // seconds before an audio track is snapped back to the video

export function trackLabels(clip: Clip): string[] {
  const n = clip.meta.media?.audioTracks ?? 0;
  return Array.from({ length: n }, (_, i) => clip.meta.audioLabels?.[i] ?? DEFAULT_LABELS[i] ?? `track ${i + 1}`);
}

/**
 * <video> only plays the first audio track, so every track is split out
 * (stream copy) and played by its own hidden <audio> through a GainNode,
 * slaved to the video. Falls back to the video's own audio if the split fails.
 */
export function useTrackMix(video: RefObject<HTMLVideoElement | null>, clip: Clip) {
  const n = clip.meta.media?.audioTracks ?? 0;
  const [levels, setLevels] = useState<Level[]>([]);
  const [ready, setReady] = useState(false);
  const nodes = useRef<{ el: HTMLAudioElement; gain: GainNode }[]>([]);
  const ctx = useRef<AudioContext | null>(null);

  useEffect(() => {
    setLevels(Array.from({ length: n }, () => ({ vol: 1, muted: false })));
    if (!n) return;
    let alive = true;
    (async () => {
      const urls = await Promise.all((await api.clipTracks(clip.path)).map(mediaSrc));
      if (!alive) return;
      const ac = new AudioContext();
      ctx.current = ac;
      nodes.current = urls.map((u) => {
        const el = new Audio();
        el.crossOrigin = "anonymous"; // Web Audio needs CORS for the loopback server
        el.preload = "auto";
        el.src = u;
        const gain = ac.createGain();
        ac.createMediaElementSource(el).connect(gain).connect(ac.destination);
        return { el, gain };
      });
      setReady(true);
    })().catch((e) => console.warn("audio track split failed, using the video's audio", e));
    return () => {
      alive = false;
      for (const { el } of nodes.current) {
        el.pause();
        el.removeAttribute("src");
        el.load();
      }
      nodes.current = [];
      ctx.current?.close();
      ctx.current = null;
      setReady(false);
      api.releaseTracks(clip.path).catch(() => {});
    };
  }, [clip.path, n]);

  // Slave the tracks to the video clock.
  useEffect(() => {
    const v = video.current;
    if (!v || !ready) return;
    v.muted = true;
    const els = () => nodes.current.map((x) => x.el);
    const align = (force: boolean) => {
      for (const a of els()) if (force || Math.abs(a.currentTime - v.currentTime) > DRIFT) a.currentTime = v.currentTime;
    };
    const onPlay = () => {
      ctx.current?.resume();
      align(true);
      for (const a of els()) a.play().catch(() => {});
    };
    const onPause = () => {
      for (const a of els()) a.pause();
      align(true);
    };
    const onSeek = () => align(true);
    const onTime = () => !v.paused && align(false);
    const onRate = () => els().forEach((a) => (a.playbackRate = v.playbackRate));
    const ev: [string, () => void][] = [["play", onPlay], ["pause", onPause], ["seeking", onSeek], ["timeupdate", onTime], ["ratechange", onRate]];
    for (const [k, f] of ev) v.addEventListener(k, f);
    if (!v.paused) onPlay();
    return () => {
      for (const [k, f] of ev) v.removeEventListener(k, f);
      v.muted = false;
    };
  }, [ready, video]);

  useEffect(() => {
    nodes.current.forEach(({ gain }, i) => {
      const l = levels[i];
      if (l) gain.gain.value = l.muted ? 0 : l.vol;
    });
  }, [levels, ready]);

  return { levels, setLevels };
}

export function Mixer({ labels, levels, onChange }: { labels: string[]; levels: Level[]; onChange: (l: Level[]) => void }) {
  const set = (i: number, p: Partial<Level>) => onChange(levels.map((l, j) => (j === i ? { ...l, ...p } : l)));
  return (
    <div className="mixer" role="group" aria-label="Audio tracks">
      {levels.map((l, i) => (
        <div className="mix-row" key={i} data-muted={l.muted}>
          <span className="mix-label mono">{labels[i]?.toUpperCase()}</span>
          <button className="mix-mute mono" aria-pressed={l.muted} onClick={() => set(i, { muted: !l.muted })} title={l.muted ? "Unmute" : "Mute"}>
            M
          </button>
          <input
            type="range"
            className="mix-slider"
            min={0}
            max={200}
            step={1}
            value={Math.round(l.vol * 100)}
            style={{ ["--fill" as string]: `${(l.vol / 2) * 100}%` }}
            onChange={(e) => set(i, { vol: Number(e.target.value) / 100 })}
            onDoubleClick={() => set(i, { vol: 1 })}
            onPointerUp={(e) => e.currentTarget.blur()}
            aria-label={`${labels[i]} volume`}
            title="Double-click to reset to 100%"
          />
          <span className="mix-val mono">{Math.round(l.vol * 100)}%</span>
        </div>
      ))}
    </div>
  );
}
