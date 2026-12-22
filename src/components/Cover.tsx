import { useState } from "react";
import { fileSrc } from "../lib/api";

export function initials(name: string) {
  return name
    .split(/[\s:-]+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0]!.toUpperCase())
    .join("");
}

/** Portrait cover art: local Steam cache / CDN, falling back to initials. */
export function Cover({ name, cover, steamAppId }: { name: string; cover?: string | null; steamAppId?: number | null }) {
  const url = cover ?? (steamAppId ? `https://cdn.cloudflare.steamstatic.com/steam/apps/${steamAppId}/library_600x900.jpg` : null);
  const [failed, setFailed] = useState(false);
  if (!url || failed) return <span className="initials">{initials(name)}</span>;
  return <img src={fileSrc(url)} alt="" draggable={false} onError={() => setFailed(true)} />;
}
