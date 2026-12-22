import { useEffect, useState } from "react";
import { api, fileSrc } from "../lib/api";

const cache = new Map<string, string>();

/** Lazily generated JPEG thumbnail (ffmpeg on the Rust side, cached on disk). */
export function Thumb({ path, alt = "" }: { path: string; alt?: string }) {
  const [src, setSrc] = useState<string | undefined>(cache.get(path));
  useEffect(() => {
    if (cache.has(path)) return setSrc(cache.get(path));
    let alive = true;
    api.clipThumbnail(path).then(
      (p) => {
        const s = fileSrc(p)!;
        cache.set(path, s);
        if (alive) setSrc(s);
      },
      () => {},
    );
    return () => {
      alive = false;
    };
  }, [path]);
  return src ? <img src={src} alt={alt} loading="lazy" draggable={false} /> : null;
}
