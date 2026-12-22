//! Minimal Steam library reader: app names from appmanifests and local cover art.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct SteamLibrary {
    /// Steam install roots (contain `appcache/` and `steamapps/`).
    roots: Vec<PathBuf>,
    /// Every `steamapps` directory across library folders.
    steamapps: Vec<PathBuf>,
    names: Mutex<HashMap<u32, Option<String>>>,
}

/// Extract `"key"  "value"` pairs from a VDF/ACF text (flat, good enough for
/// `name` and `path`).
pub fn vdf_values<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let needle = format!("\"{key}\"");
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let rest = l.strip_prefix(needle.as_str())?.trim();
            rest.strip_prefix('"')?.strip_suffix('"')
        })
        .collect()
}

impl SteamLibrary {
    pub fn discover() -> Self {
        let home = dirs::home_dir().unwrap_or_default();
        let candidates = [
            home.join(".local/share/Steam"),
            home.join(".steam/steam"),
            home.join(".steam/root"),
            home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        ];
        let mut roots: Vec<PathBuf> = vec![];
        for c in candidates {
            if let Ok(real) = c.canonicalize() {
                if real.join("steamapps").is_dir() && !roots.contains(&real) {
                    roots.push(real);
                }
            }
        }
        Self::from_roots(roots)
    }

    pub fn from_roots(roots: Vec<PathBuf>) -> Self {
        let mut steamapps: Vec<PathBuf> = vec![];
        for r in &roots {
            let main = r.join("steamapps");
            if !steamapps.contains(&main) {
                steamapps.push(main.clone());
            }
            if let Ok(vdf) = std::fs::read_to_string(main.join("libraryfolders.vdf")) {
                for p in vdf_values(&vdf, "path") {
                    let sa = Path::new(&p.replace("\\\\", "/")).join("steamapps");
                    if sa.is_dir() && !steamapps.contains(&sa) {
                        steamapps.push(sa);
                    }
                }
            }
        }
        Self { roots, steamapps, names: Mutex::new(HashMap::new()) }
    }

    pub fn app_name(&self, appid: u32) -> Option<String> {
        if let Some(n) = self.names.lock().unwrap().get(&appid) {
            return n.clone();
        }
        let found = self.steamapps.iter().find_map(|sa| {
            let acf = std::fs::read_to_string(sa.join(format!("appmanifest_{appid}.acf"))).ok()?;
            vdf_values(&acf, "name").first().map(|s| s.to_string())
        });
        self.names.lock().unwrap().insert(appid, found.clone());
        found
    }

    /// Local portrait cover if Steam has cached one, otherwise the public CDN URL.
    pub fn cover(&self, appid: u32) -> String {
        for r in &self.roots {
            let cache = r.join("appcache/librarycache");
            let flat = cache.join(format!("{appid}_library_600x900.jpg"));
            if flat.is_file() {
                return flat.to_string_lossy().into_owned();
            }
            if let Some(p) = find_file(&cache.join(appid.to_string()), "library_600x900", 2) {
                return p.to_string_lossy().into_owned();
            }
        }
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900.jpg")
    }
}

fn find_file(dir: &Path, prefix: &str, depth: u32) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut subdirs = vec![];
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            subdirs.push(p);
        } else if e.file_name().to_string_lossy().starts_with(prefix) {
            return Some(p);
        }
    }
    if depth > 0 {
        for d in subdirs {
            if let Some(p) = find_file(&d, prefix, depth - 1) {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_manifest_and_cover() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("Steam");
        let sa = root.join("steamapps");
        std::fs::create_dir_all(&sa).unwrap();
        std::fs::write(sa.join("appmanifest_123.acf"), "\"AppState\"\n{\n\t\"appid\"\t\t\"123\"\n\t\"name\"\t\t\"Some Game\"\n}\n").unwrap();
        let cdir = root.join("appcache/librarycache/123/abcdef");
        std::fs::create_dir_all(&cdir).unwrap();
        std::fs::write(cdir.join("library_600x900.jpg"), b"x").unwrap();

        let lib = SteamLibrary::from_roots(vec![root]);
        assert_eq!(lib.app_name(123).as_deref(), Some("Some Game"));
        assert_eq!(lib.app_name(999), None);
        assert!(lib.cover(123).ends_with("abcdef/library_600x900.jpg"));
        assert!(lib.cover(999).starts_with("https://"));
    }
}
