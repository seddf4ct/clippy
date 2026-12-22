import { useEffect, useRef, useState } from "react";
import { Keys } from "./Kbd";

const MODS = new Set(["Control", "Shift", "Alt", "Meta", "AltGraph", "OS"]);
const NAMED: Record<string, string> = {
  " ": "Space", ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right",
  Escape: "Escape", Enter: "Enter", Tab: "Tab", Backspace: "Backspace", Delete: "Delete", Insert: "Insert",
  Home: "Home", End: "End", PageUp: "PageUp", PageDown: "PageDown", PrintScreen: "PrintScreen",
  Pause: "Pause", ScrollLock: "ScrollLock",
};

/** KeyboardEvent -> "Ctrl+Shift+S" / "F8", or null if incomplete/unsupported. */
export function toAccelerator(e: KeyboardEvent): string | null {
  if (MODS.has(e.key)) return null;
  let key: string | null = null;
  if (/^F([1-9]|1\d|2[0-4])$/.test(e.key)) key = e.key;
  else if (/^Key[A-Z]$/.test(e.code)) key = e.code.slice(3);
  else if (/^Digit\d$/.test(e.code)) key = e.code.slice(5);
  else if (/^Numpad\d$/.test(e.code)) key = e.code;
  else if (NAMED[e.key]) key = NAMED[e.key];
  if (!key) return null;
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean) as string[];
  // A bare letter/digit would fire while typing in game chat.
  const bareOk = /^F\d+$/.test(key) || ["PrintScreen", "Pause", "ScrollLock", "Insert", "Home", "End", "PageUp", "PageDown"].includes(key) || key.startsWith("Numpad");
  if (mods.length === 0 && !bareOk) return null;
  return [...mods, key].join("+");
}

export function KeybindRecorder({ value, onChange }: { value: string; onChange: (accel: string) => void }) {
  const [listening, setListening] = useState(false);
  const [hint, setHint] = useState<string | null>(null);
  const btn = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!listening) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey) {
        setListening(false);
        setHint(null);
        return;
      }
      if (MODS.has(e.key)) {
        const held = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean).join("+");
        setHint(held ? `${held}+…` : null);
        return;
      }
      const accel = toAccelerator(e);
      if (!accel) {
        setHint("Add a modifier, or use an F-key");
        return;
      }
      setListening(false);
      setHint(null);
      onChange(accel);
    };
    const cancel = () => setListening(false);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("blur", cancel);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("blur", cancel);
    };
  }, [listening, onChange]);

  return (
    <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
      {hint && <span className="muted mono" style={{ fontSize: 12 }}>{hint}</span>}
      <button
        ref={btn}
        className="btn recorder-btn"
        data-listening={listening}
        onClick={() => {
          setHint(null);
          setListening((l) => !l);
        }}
        title={listening ? "Press a key combination, Esc to cancel" : "Click to record a new shortcut"}
      >
        {listening ? <span>Press keys…</span> : <Keys accel={value} />}
      </button>
    </div>
  );
}
