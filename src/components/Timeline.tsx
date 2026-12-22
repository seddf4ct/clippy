import { useMemo, useRef } from "react";
import { timecode } from "../lib/format";

interface Props {
  duration: number;
  time: number;
  inPt: number;
  outPt: number;
  onSeek: (t: number) => void;
  onRange: (inPt: number, outPt: number) => void;
}

const STEPS = [0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300];
const MIN_SEL = 0.2;

/** Dual-handle trim timeline with a scrubbing playhead. */
export function Timeline({ duration, time, inPt, outPt, onSeek, onRange }: Props) {
  const el = useRef<HTMLDivElement>(null);
  const d = Math.max(duration, 0.001);
  const pct = (t: number) => `${(Math.min(Math.max(t, 0), d) / d) * 100}%`;

  const ticks = useMemo(() => {
    const step = STEPS.find((s) => d / s <= 10) ?? 600;
    const out: number[] = [];
    for (let t = 0; t <= d + 1e-6; t += step) out.push(t);
    return out;
  }, [d]);

  const timeAt = (clientX: number) => {
    const r = el.current!.getBoundingClientRect();
    return Math.min(Math.max((clientX - r.left) / r.width, 0), 1) * d;
  };

  const drag = (kind: "in" | "out" | "scrub") => (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture(e.pointerId);
    const apply = (x: number) => {
      const t = timeAt(x);
      if (kind === "in") {
        const v = Math.min(t, outPt - MIN_SEL);
        onRange(Math.max(0, v), outPt);
        onSeek(Math.max(0, v));
      } else if (kind === "out") {
        const v = Math.max(t, inPt + MIN_SEL);
        onRange(inPt, Math.min(d, v));
        onSeek(Math.min(d, v));
      } else onSeek(t);
    };
    apply(e.clientX);
    const move = (ev: PointerEvent) => apply(ev.clientX);
    const up = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
  };

  return (
    <div className="timeline" ref={el} onPointerDown={drag("scrub")} role="slider" aria-label="Playhead" aria-valuemin={0} aria-valuemax={d} aria-valuenow={time}>
      <div className="ruler">
        {ticks.map((t) => (
          <span key={t} className="tick mono" style={{ left: pct(t) }}>{timecode(t, false)}</span>
        ))}
      </div>
      <div className="track">
        <div className="dim" style={{ left: 0, width: pct(inPt) }} />
        <div className="dim" style={{ left: pct(outPt), right: 0 }} />
      </div>
      <div className="sel" style={{ left: pct(inPt), width: `calc(${pct(outPt)} - ${pct(inPt)})` }} />
      <div className="handle handle-in" style={{ left: pct(inPt) }} onPointerDown={drag("in")} title="Trim start (I)" />
      <div className="handle handle-out" style={{ left: pct(outPt) }} onPointerDown={drag("out")} title="Trim end (O)" />
      <div className="playhead" style={{ left: pct(time) }} />
    </div>
  );
}
