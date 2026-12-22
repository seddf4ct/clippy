import { useCallback, useEffect, useState } from "react";
import { Sidebar, type View } from "./components/Sidebar";
import { Library } from "./views/Library";
import { Editor } from "./views/Editor";
import { Games } from "./views/Games";
import { Settings } from "./views/Settings";
import { useClips, useNotice, useSnapshot } from "./lib/store";
import { api } from "./lib/api";
import type { Clip, Config } from "./lib/types";

export function App() {
  const [snap, setSnap] = useSnapshot();
  const { clips, refresh, setClips } = useClips();
  const { notice, show } = useNotice();
  const [view, setView] = useState<View>("library");
  const [editing, setEditing] = useState<Clip | null>(null);
  const [gameFilter, setGameFilter] = useState<string | null>(null);

  const saveConfig = useCallback(
    async (c: Config) => {
      try {
        setSnap(await api.setConfig(c));
      } catch (e) {
        show(String(e), "error");
      }
    },
    [setSnap, show],
  );

  const saveClip = useCallback(async () => {
    try {
      const c = await api.saveClip();
      show(`Saved ${c.title}`);
    } catch (e) {
      show(String(e), "error");
    }
  }, [show]);

  const toggleBuffer = useCallback(async () => {
    try {
      setSnap(snap?.recorder.running ? await api.stopBuffer() : await api.startBuffer());
    } catch (e) {
      show(String(e), "error");
    }
  }, [snap, setSnap, show]);

  // Global view shortcuts: Ctrl+1/2/3 (editor has its own keymap).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (editing || !(e.ctrlKey || e.metaKey)) return;
      const map: Record<string, View> = { "1": "library", "2": "games", "3": "settings" };
      if (map[e.key]) {
        e.preventDefault();
        setView(map[e.key]);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [editing]);

  const openGame = (gameId: string) => {
    setGameFilter(gameId);
    setView("library");
  };

  return (
    <div className="app">
      <Sidebar
        view={editing ? "library" : view}
        onView={(v) => {
          setEditing(null);
          setView(v);
          if (v === "library") setGameFilter(null);
        }}
        snap={snap}
        clipCount={clips?.length ?? 0}
        onSave={saveClip}
        onToggle={toggleBuffer}
      />
      <main className="main">
        {editing ? (
          <Editor
            clip={editing}
            onClose={() => setEditing(null)}
            onExported={(c) => {
              refresh();
              show(`Exported ${c.fileName}`);
            }}
            onRenamed={(c) => {
              setEditing(c);
              setClips((cs) => cs?.map((x) => (x.path === c.path ? c : x)) ?? null);
            }}
            notify={show}
          />
        ) : view === "library" ? (
          <Library
            clips={clips}
            gameFilter={gameFilter}
            onGameFilter={setGameFilter}
            onOpen={setEditing}
            onChanged={refresh}
            snap={snap}
            notify={show}
          />
        ) : view === "games" ? (
          <Games clips={clips ?? []} snap={snap} onSaveConfig={saveConfig} onOpenGame={openGame} />
        ) : (
          snap && <Settings snap={snap} onSave={saveConfig} notify={show} />
        )}
      </main>
      {notice && (
        <div className="toastbar" data-kind={notice.kind} key={notice.id} role="status">
          {notice.text}
        </div>
      )}
    </div>
  );
}
