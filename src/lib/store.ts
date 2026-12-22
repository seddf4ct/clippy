import { useCallback, useEffect, useState } from "react";
import { api, listen } from "./api";
import type { Clip, Snapshot } from "./types";

/** Live backend snapshot (config, recorder, detected game, hotkey). */
export function useSnapshot() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  useEffect(() => {
    let alive = true;
    api.getState().then((s) => alive && setSnap(s));
    const subs = [
      listen<Snapshot>("state", (s) => setSnap(s)),
      listen("recorder-status", () => api.getState().then((s) => alive && setSnap(s))),
    ];
    return () => {
      alive = false;
      subs.forEach((p) => p.then((u) => u()));
    };
  }, []);
  return [snap, setSnap] as const;
}

export function useClips() {
  const [clips, setClips] = useState<Clip[] | null>(null);
  const refresh = useCallback(() => api.listClips().then(setClips), []);
  useEffect(() => {
    refresh();
    const u = listen<Clip>("clip-saved", () => refresh());
    return () => void u.then((f) => f());
  }, [refresh]);
  return { clips, refresh, setClips };
}

export interface Notice {
  id: number;
  kind: "info" | "error";
  text: string;
}

let seq = 0;
export function useNotice() {
  const [notice, setNotice] = useState<Notice | null>(null);
  const show = useCallback((text: string, kind: Notice["kind"] = "info") => {
    const id = ++seq;
    setNotice({ id, kind, text });
    setTimeout(() => setNotice((n) => (n?.id === id ? null : n)), kind === "error" ? 5000 : 2600);
  }, []);
  return { notice, show };
}
