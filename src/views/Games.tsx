import { useEffect, useMemo, useState } from "react";
import { Plus, X } from "lucide-react";
import type { Clip, Config, GameEntry, RunningProc, Snapshot } from "../lib/types";
import { api } from "../lib/api";
import { relativeTime } from "../lib/format";
import { groupByGame } from "./Library";
import { Cover } from "../components/Cover";

interface Props {
  clips: Clip[];
  snap: Snapshot | null;
  onSaveConfig: (c: Config) => Promise<void>;
  onOpenGame: (id: string) => void;
}

export function Games({ clips, snap, onSaveConfig, onOpenGame }: Props) {
  const groups = useMemo(() => groupByGame(clips), [clips]);
  const [entries, setEntries] = useState<GameEntry[]>([]);
  const [name, setName] = useState("");
  const [exe, setExe] = useState("");
  const [picking, setPicking] = useState<RunningProc[] | null>(null);
  const live = snap?.game;

  useEffect(() => {
    api.listGames().then(setEntries);
  }, [snap?.config.customGames]);

  const custom = snap?.config.customGames ?? [];
  const builtinCount = entries.filter((e) => !e.custom).length;

  const add = async (gname: string, gexe: string) => {
    if (!snap || !gname.trim() || !gexe.trim()) return;
    const executable = gexe.trim().split(/[\\/]/).pop()!;
    if (custom.some((c) => c.executable.toLowerCase() === executable.toLowerCase())) return;
    await onSaveConfig({ ...snap.config, customGames: [...custom, { name: gname.trim(), executable }] });
    setName("");
    setExe("");
  };
  const remove = (executable: string) => snap && onSaveConfig({ ...snap.config, customGames: custom.filter((c) => c.executable !== executable) });

  // Show the running game even before it has any clips.
  const tiles = live && !groups.some((g) => g.id === live.id)
    ? [{ id: live.id, name: live.name, cover: live.cover, steamAppId: live.steamAppId, clips: [] as Clip[], latest: 0 }, ...groups]
    : groups;

  return (
    <>
      <header className="topbar">
        <h1>Games</h1>
        <span className="sub mono">{tiles.length}</span>
      </header>
      <div className="content">
        <div className="page" style={{ maxWidth: 1100 }}>
          {tiles.length > 0 && (
            <div className="game-list" style={{ marginTop: 16 }}>
              {tiles.map((g) => (
                <div className="game-tile" key={g.id} onClick={() => g.clips.length && onOpenGame(g.id)} role="button" tabIndex={0} onKeyDown={(e) => e.key === "Enter" && g.clips.length && onOpenGame(g.id)}>
                  <div className="game-cover">
                    <Cover name={g.name} cover={g.cover} steamAppId={g.steamAppId} />
                    {live?.id === g.id && (
                      <span className="game-live"><span className="rec-dot" data-on={snap?.recorder.running} />Running</span>
                    )}
                  </div>
                  <div>
                    <div className="card-title">{g.name}</div>
                    <div className="card-meta mono">
                      {g.clips.length} {g.clips.length === 1 ? "clip" : "clips"}
                      {g.latest > 0 && <><span className="sep">·</span>{relativeTime(g.latest)}</>}
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}

          <section className="section">
            <div className="section-head">
              <h2>Detection</h2>
              <p>
                {builtinCount} known games, plus any Steam title through <span className="code">SteamAppId</span> and Lutris through <span className="code">GAME_NAME</span>.
                Proton and Wine wrappers are looked through.
              </p>
            </div>
            <div className="rows">
              <div className="row">
                <div className="row-text">
                  <span className="row-label">Currently detected</span>
                  <span className="row-hint">
                    {live ? (
                      <>
                        {live.name} <span className="code">{live.exe}</span> pid <span className="mono">{live.pid}</span> via {live.source}
                      </>
                    ) : (
                      "Nothing running that looks like a game."
                    )}
                  </span>
                </div>
              </div>
            </div>
          </section>

          <section className="section">
            <div className="section-head">
              <h2>Custom games</h2>
              <p>Executables Clippy should treat as games. Match is on the file name, e.g. <span className="code">eldenring.exe</span> or <span className="code">factorio</span>.</p>
            </div>
            <div className="rows">
              {custom.length > 0 && (
                <table className="table">
                  <thead>
                    <tr><th>Name</th><th>Executable</th><th style={{ width: 40 }} /></tr>
                  </thead>
                  <tbody>
                    {custom.map((c) => (
                      <tr key={c.executable}>
                        <td>{c.name}</td>
                        <td className="mono">{c.executable}</td>
                        <td>
                          <button className="btn btn-ghost btn-icon btn-danger" style={{ height: 22, width: 22 }} onClick={() => remove(c.executable)} title="Remove">
                            <X size={13} />
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
              <form className="row" style={{ borderTop: custom.length ? "1px solid var(--line)" : undefined }} onSubmit={(e) => { e.preventDefault(); add(name, exe); }}>
                <input className="input" placeholder="Display name" value={name} onChange={(e) => setName(e.target.value)} style={{ width: 200 }} />
                <input className="input mono" placeholder="game.exe or binary" value={exe} onChange={(e) => setExe(e.target.value)} style={{ flex: 1 }} />
                <button className="btn" type="submit" disabled={!name.trim() || !exe.trim()}><Plus size={13} />Add</button>
                <button className="btn btn-ghost" type="button" onClick={() => api.runningProcesses().then(setPicking)}>Pick running…</button>
              </form>
            </div>
          </section>
        </div>
      </div>

      {picking && (
        <div className="modal-back" onClick={() => setPicking(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()} role="dialog" aria-label="Pick a running program">
            <div className="modal-head">
              Running programs
              <span className="spacer" style={{ flex: 1 }} />
              <button className="btn btn-ghost btn-icon" onClick={() => setPicking(null)}><X size={14} /></button>
            </div>
            <div className="modal-body">
              {picking.map((p) => (
                <button
                  key={p.pid}
                  className="pick"
                  onClick={() => {
                    setExe(p.exe);
                    setName((n) => n || p.exe.replace(/\.(exe|x86_64|bin)$/i, ""));
                    setPicking(null);
                  }}
                >
                  <span className="mono" style={{ flex: 1 }}>{p.exe}</span>
                  <span className="mono faint" style={{ fontSize: 11 }}>{p.pid}</span>
                </button>
              ))}
            </div>
          </div>
        </div>
      )}
    </>
  );
}
