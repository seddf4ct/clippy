import { useEffect, useMemo, useRef, useState } from "react";
import { FolderOpen, Search, Trash2 } from "lucide-react";
import type { Clip, Snapshot } from "../lib/types";
import { api } from "../lib/api";
import { bytes, relativeTime, timecode } from "../lib/format";
import { Thumb } from "../components/Thumb";
import { Cover } from "../components/Cover";
import { Keys } from "../components/Kbd";

interface Props {
  clips: Clip[] | null;
  gameFilter: string | null;
  onGameFilter: (id: string | null) => void;
  onOpen: (c: Clip) => void;
  onChanged: () => void;
  snap: Snapshot | null;
  notify: (t: string, k?: "info" | "error") => void;
}

interface Group {
  id: string;
  name: string;
  cover: string | null;
  steamAppId: number | null;
  clips: Clip[];
  latest: number;
}

export function groupByGame(clips: Clip[]): Group[] {
  const m = new Map<string, Group>();
  for (const c of clips) {
    const g = m.get(c.meta.gameId) ?? { id: c.meta.gameId, name: c.meta.gameName, cover: c.meta.cover, steamAppId: c.meta.steamAppId, clips: [], latest: 0 };
    g.clips.push(c);
    g.latest = Math.max(g.latest, c.meta.createdAt);
    g.cover ??= c.meta.cover;
    m.set(c.meta.gameId, g);
  }
  return [...m.values()].sort((a, b) => b.latest - a.latest);
}

export function Library({ clips, gameFilter, onGameFilter, onOpen, onChanged, snap, notify }: Props) {
  const [q, setQ] = useState("");
  const [focused, setFocused] = useState<string | null>(null);
  const search = useRef<HTMLInputElement>(null);

  const filtered = useMemo(() => {
    const needle = q.trim().toLowerCase();
    return (clips ?? []).filter(
      (c) => (!gameFilter || c.meta.gameId === gameFilter) && (!needle || c.title.toLowerCase().includes(needle) || c.meta.gameName.toLowerCase().includes(needle)),
    );
  }, [clips, q, gameFilter]);
  const groups = useMemo(() => groupByGame(filtered), [filtered]);
  const allGroups = useMemo(() => groupByGame(clips ?? []), [clips]);
  const flat = useMemo(() => groups.flatMap((g) => g.clips), [groups]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement)?.tagName === "INPUT";
      if (e.key === "/" && !typing) {
        e.preventDefault();
        search.current?.focus();
        return;
      }
      if (typing) {
        if (e.key === "Escape") (e.target as HTMLInputElement).blur();
        return;
      }
      const sel = flat.find((c) => c.path === focused);
      if (e.key === "Enter" && sel) onOpen(sel);
      if (e.key === "Delete" && sel) trash(sel);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  async function trash(c: Clip) {
    try {
      await api.trashClip(c.path);
      notify(`Moved ${c.fileName} to Trash`);
      onChanged();
    } catch (e) {
      notify(String(e), "error");
    }
  }

  const total = filtered.reduce((n, c) => n + c.sizeBytes, 0);

  return (
    <>
      <header className="topbar">
        <h1>Library</h1>
        <span className="sub mono">{filtered.length} clips · {bytes(total)}</span>
        <span className="spacer" />
        <select className="select" value={gameFilter ?? ""} onChange={(e) => onGameFilter(e.target.value || null)} aria-label="Filter by game">
          <option value="">All games</option>
          {allGroups.map((g) => (
            <option key={g.id} value={g.id}>{g.name}</option>
          ))}
        </select>
        <div style={{ position: "relative" }}>
          <Search size={13} style={{ position: "absolute", left: 8, top: 7.5, color: "var(--faint)" }} />
          <input ref={search} className="input" style={{ paddingLeft: 26, width: 200 }} placeholder="Search clips" value={q} onChange={(e) => setQ(e.target.value)} />
          {!q && <span className="kbd" style={{ position: "absolute", right: 6, top: 5 }}>/</span>}
        </div>
        {snap && (
          <button className="btn btn-ghost btn-icon" title="Open clips folder" onClick={() => api.revealClip(snap.config.clipsDir).catch(() => {})}>
            <FolderOpen size={15} strokeWidth={1.75} />
          </button>
        )}
      </header>
      <div className="content">
        {clips === null ? null : clips.length === 0 ? (
          <EmptyLibrary snap={snap} />
        ) : filtered.length === 0 ? (
          <div className="empty"><div className="empty-inner"><p>No clips match.</p></div></div>
        ) : (
          <div className="lib">
            {groups.map((g) => (
              <section className="group" key={g.id}>
                <div className="group-head">
                  <span className="group-cover" style={{ overflow: "hidden", display: "grid", placeItems: "center", fontSize: 8 }}>
                    <Cover name={g.name} cover={g.cover} steamAppId={g.steamAppId} />
                  </span>
                  <span className="group-title">{g.name}</span>
                  <span className="group-count mono">{g.clips.length}</span>
                  <span className="group-line" />
                </div>
                <div className="grid">
                  {g.clips.map((c) => (
                    <article
                      key={c.path}
                      className="card"
                      tabIndex={0}
                      onFocus={() => setFocused(c.path)}
                      onDoubleClick={() => onOpen(c)}
                      onClick={() => onOpen(c)}
                      aria-label={c.title}
                    >
                      <div className="card-thumb">
                        <Thumb path={c.path} />
                        {c.meta.origin === "export" && <span className="tag card-origin">Edited</span>}
                        {c.meta.media && <span className="card-dur mono">{timecode(c.meta.media.duration, false)}</span>}
                      </div>
                      <div className="card-body">
                        <div className="card-title" title={c.title}>{c.title}</div>
                        <div className="card-meta">
                          <span>{relativeTime(c.meta.createdAt)}</span>
                          <span className="sep">·</span>
                          <span className="mono">{bytes(c.sizeBytes)}</span>
                          {c.meta.media && (
                            <>
                              <span className="sep">·</span>
                              <span className="mono">{c.meta.media.height}p{Math.round(c.meta.media.fps)}</span>
                            </>
                          )}
                          <button
                            className="btn btn-ghost btn-icon btn-danger"
                            style={{ marginLeft: "auto", height: 20, width: 20 }}
                            title="Move to Trash (Del)"
                            onClick={(e) => {
                              e.stopPropagation();
                              trash(c);
                            }}
                          >
                            <Trash2 size={13} strokeWidth={1.75} />
                          </button>
                        </div>
                      </div>
                    </article>
                  ))}
                </div>
              </section>
            ))}
          </div>
        )}
      </div>
    </>
  );
}

function EmptyLibrary({ snap }: { snap: Snapshot | null }) {
  const key = snap?.hotkey.trigger || snap?.config.hotkey || "F8";
  return (
    <div className="empty">
      <div className="empty-inner">
        <h2>No clips yet</h2>
        <p>
          Launch a game and Clippy starts the replay buffer on its own. Press <Keys accel={key} /> to keep the last{" "}
          {snap ? snap.config.bufferSecs : 30} seconds.
        </p>
        <p className="faint" style={{ fontSize: 12 }}>
          You can also bind <span className="code">clippy --save-clip</span> in your desktop's shortcut settings.
        </p>
      </div>
    </div>
  );
}
