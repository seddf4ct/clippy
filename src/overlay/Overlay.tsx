import { useEffect, useState } from "react";
import { listen } from "../lib/api";
import type { Toast } from "../lib/types";

const FADE_IN = 160;
const FADE_OUT = 320;

type Phase = "in" | "shown" | "out";

/** The click-through HUD pill. Lives in its own transparent window. */
export function Overlay() {
  const [toast, setToast] = useState<Toast | null>(null);
  const [phase, setPhase] = useState<Phase>("in");

  useEffect(() => {
    const timers: number[] = [];
    const sub = listen<Toast>("overlay:toast", (t) => {
      timers.splice(0).forEach(clearTimeout);
      setToast(t);
      setPhase("in");
      timers.push(window.setTimeout(() => setPhase("shown"), 16));
      timers.push(window.setTimeout(() => setPhase("out"), Math.max(FADE_IN, t.durationMs - FADE_OUT)));
      timers.push(window.setTimeout(() => setToast((cur) => (cur?.id === t.id ? null : cur)), t.durationMs + 40));
    });
    // Dev preview: ?demo=active|saved
    const demo = new URLSearchParams(location.search).get("demo");
    if (demo) {
      setToast({ id: 1, kind: demo as Toast["kind"], title: demo === "saved" ? "Clip saved (30s)" : "Clippy active • Counter-Strike 2", detail: demo === "saved" ? null : "Replay 30s", badge: demo === "saved" ? null : "F8", durationMs: 1e9, corner: "top-right" });
      setPhase("shown");
    }
    return () => {
      timers.forEach(clearTimeout);
      sub.then((u) => u());
    };
  }, []);

  if (!toast) return null;
  const right = toast.corner.endsWith("right");
  const bottom = toast.corner.startsWith("bottom");
  return (
    <div className="ov-wrap" style={{ justifyContent: right ? "flex-end" : "flex-start", alignItems: bottom ? "flex-end" : "flex-start" }}>
      <div className="ov-pill" data-phase={phase} data-kind={toast.kind} data-from={bottom ? "bottom" : "top"} role="status">
        {toast.kind === "saved" ? (
          <svg className="ov-check" width="12" height="12" viewBox="0 0 12 12" aria-hidden><path d="M2.5 6.2l2.3 2.3 4.7-5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" /></svg>
        ) : (
          <span className="ov-dot" data-kind={toast.kind} />
        )}
        <span className="ov-title">{toast.title}</span>
        {toast.detail && <span className="ov-detail">{toast.detail}</span>}
        {toast.badge && <span className="ov-kbd">{toast.badge}</span>}
      </div>
    </div>
  );
}
