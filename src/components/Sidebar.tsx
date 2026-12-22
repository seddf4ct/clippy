import { Film, Gamepad2, SlidersHorizontal } from "lucide-react";
import type { Snapshot } from "../lib/types";
import { bufferLabel } from "../lib/format";
import { Keys } from "./Kbd";

export type View = "library" | "games" | "settings";

const NAV: { id: View; label: string; icon: typeof Film; key: string }[] = [
  { id: "library", label: "Library", icon: Film, key: "1" },
  { id: "games", label: "Games", icon: Gamepad2, key: "2" },
  { id: "settings", label: "Settings", icon: SlidersHorizontal, key: "3" },
];

interface Props {
  view: View;
  onView: (v: View) => void;
  snap: Snapshot | null;
  clipCount: number;
  onSave: () => void;
  onToggle: () => void;
}

export function Sidebar({ view, onView, snap, clipCount, onSave, onToggle }: Props) {
  const rec = snap?.recorder;
  const running = !!rec?.running;
  const trigger = snap?.hotkey.backend === "portal" && snap.hotkey.trigger ? snap.hotkey.trigger : snap?.config.hotkey ?? "";

  return (
    <aside className="sidebar">
      <div className="brand">
        <span className="brand-mark"><i /></span>
        <span className="brand-name">Clippy</span>
        <span className="brand-ver mono">0.2.1</span>
      </div>
      <nav className="nav" aria-label="Sections">
        {NAV.map(({ id, label, icon: Icon, key }) => (
          <button key={id} className="nav-item" aria-current={view === id ? "page" : undefined} onClick={() => onView(id)} title={`${label} (Ctrl+${key})`}>
            <Icon size={15} strokeWidth={1.75} />
            {label}
            {id === "library" ? <span className="count mono">{clipCount}</span> : <span className="count mono">^{key}</span>}
          </button>
        ))}
      </nav>

      <div className="status" aria-live="polite">
        <div className="status-row">
          <span className="rec-dot" data-on={running} />
          <span className="status-label">{running ? "Replay buffer" : "Buffer off"}</span>
          <span style={{ marginLeft: "auto" }}>
            <button className="btn btn-ghost" style={{ height: 22, padding: "0 6px", fontSize: 12 }} onClick={onToggle}>
              {running ? "Stop" : "Start"}
            </button>
          </span>
        </div>
        <div className="status-row">
          <span className="status-game">{snap?.game ? snap.game.name : running ? "No game detected" : "Waiting for a game"}</span>
        </div>
        {snap && (
          <div className="status-meta mono">
            <span>{bufferLabel(snap.config.bufferSecs)} @ {snap.config.fps}fps</span>
            <span>{snap.session === "wayland" ? "Wayland" : snap.session === "x11" ? "X11" : "?"}</span>
          </div>
        )}
        {rec?.lastError && <div className="status-error">{rec.lastError}</div>}
        <button className="btn btn-primary btn-block" disabled={!running} onClick={onSave} title="Save the replay buffer now">
          Save clip
          {trigger && <span style={{ marginLeft: "auto" }}><Keys accel={trigger} /></span>}
        </button>
      </div>
    </aside>
  );
}
