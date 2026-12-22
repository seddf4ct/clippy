import type { CropRect } from "../lib/types";

interface Props {
  /** Source video size in pixels. */
  srcW: number;
  srcH: number;
  /** Rendered size of the video element in CSS px. */
  viewW: number;
  viewH: number;
  rect: CropRect;
  /** width / height, or null for free-form. */
  aspect: number | null;
  onChange: (r: CropRect) => void;
}

type Corner = "nw" | "ne" | "sw" | "se";
const MIN = 64;

export function fitAspect(srcW: number, srcH: number, aspect: number | null): CropRect {
  if (!aspect) return { x: 0, y: 0, w: srcW, h: srcH };
  let w = srcW;
  let h = Math.round(w / aspect);
  if (h > srcH) {
    h = srcH;
    w = Math.round(h * aspect);
  }
  return { x: Math.round((srcW - w) / 2), y: Math.round((srcH - h) / 2), w, h };
}

/** Interactive spatial crop overlay; all math in source pixels. */
export function CropBox({ srcW, srcH, viewW, viewH, rect, aspect, onChange }: Props) {
  const s = viewW / srcW;
  const clamp = (r: CropRect): CropRect => {
    const w = Math.min(Math.max(r.w, MIN), srcW);
    const h = Math.min(Math.max(r.h, MIN), srcH);
    return { w: Math.round(w), h: Math.round(h), x: Math.round(Math.min(Math.max(r.x, 0), srcW - w)), y: Math.round(Math.min(Math.max(r.y, 0), srcH - h)) };
  };

  const start = (mode: "move" | Corner) => (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const t = e.currentTarget as HTMLElement;
    t.setPointerCapture(e.pointerId);
    const x0 = e.clientX;
    const y0 = e.clientY;
    const r0 = rect;
    const move = (ev: PointerEvent) => {
      const dx = (ev.clientX - x0) / s;
      const dy = (ev.clientY - y0) / s;
      if (mode === "move") return onChange(clamp({ ...r0, x: r0.x + dx, y: r0.y + dy }));
      // Anchor is the opposite corner.
      const ax = mode.includes("w") ? r0.x + r0.w : r0.x;
      const ay = mode.includes("n") ? r0.y + r0.h : r0.y;
      let px = mode.includes("w") ? r0.x + dx : r0.x + r0.w + dx;
      let py = mode.includes("n") ? r0.y + dy : r0.y + r0.h + dy;
      px = Math.min(Math.max(px, 0), srcW);
      py = Math.min(Math.max(py, 0), srcH);
      let w = Math.max(Math.abs(px - ax), MIN);
      let h = Math.max(Math.abs(py - ay), MIN);
      if (aspect) {
        // Follow the dominant axis, then shrink to stay inside the frame.
        if (w / h > aspect) h = w / aspect;
        else w = h * aspect;
        const maxW = mode.includes("w") ? ax : srcW - ax;
        const maxH = mode.includes("n") ? ay : srcH - ay;
        const k = Math.min(1, maxW / w, maxH / h);
        w *= k;
        h *= k;
      }
      const x = mode.includes("w") ? ax - w : ax;
      const y = mode.includes("n") ? ay - h : ay;
      onChange(clamp({ x, y, w, h }));
    };
    const up = () => {
      t.removeEventListener("pointermove", move);
      t.removeEventListener("pointerup", up);
    };
    t.addEventListener("pointermove", move);
    t.addEventListener("pointerup", up);
  };

  const L = rect.x * s;
  const T = rect.y * s;
  const W = rect.w * s;
  const H = rect.h * s;
  const handle = (c: Corner): React.CSSProperties => ({
    left: c.includes("w") ? -5 : undefined,
    right: c.includes("e") ? -5 : undefined,
    top: c.includes("n") ? -5 : undefined,
    bottom: c.includes("s") ? -5 : undefined,
    cursor: c === "nw" || c === "se" ? "nwse-resize" : "nesw-resize",
  });

  return (
    <div className="crop-layer" style={{ width: viewW, height: viewH }}>
      <div className="crop-shade" style={{ left: 0, top: 0, width: viewW, height: T }} />
      <div className="crop-shade" style={{ left: 0, top: T + H, width: viewW, height: viewH - T - H }} />
      <div className="crop-shade" style={{ left: 0, top: T, width: L, height: H }} />
      <div className="crop-shade" style={{ left: L + W, top: T, width: viewW - L - W, height: H }} />
      <div className="crop-box" style={{ left: L, top: T, width: W, height: H }} onPointerDown={start("move")}>
        <span className="third-v" style={{ left: "33.333%" }} />
        <span className="third-v" style={{ left: "66.666%" }} />
        <span className="third-h" style={{ top: "33.333%" }} />
        <span className="third-h" style={{ top: "66.666%" }} />
        <span className="crop-size mono">{rect.w}×{rect.h}</span>
        {(["nw", "ne", "sw", "se"] as Corner[]).map((c) => (
          <span key={c} className="crop-h" style={handle(c)} onPointerDown={start(c)} />
        ))}
      </div>
    </div>
  );
}
