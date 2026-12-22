use crate::config::CustomGame;
use crate::steam::SteamLibrary;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const BUILTIN_DB: &str = include_str!("../data/games.json");

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GameEntry {
    pub name: String,
    #[serde(default)]
    pub executables: Vec<String>,
    /// Lower-case substrings matched against the joined command line.
    #[serde(default)]
    pub cmdline: Vec<String>,
    #[serde(default)]
    pub steam_app_id: Option<u32>,
    #[serde(default, skip_deserializing)]
    pub custom: bool,
}

#[derive(Deserialize)]
struct DbFile {
    wrappers: Vec<String>,
    ignore: Vec<String>,
    games: Vec<GameEntry>,
}

/// What a detected game looks like to the rest of the app.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GameInfo {
    /// Stable slug, used as the library folder key.
    pub id: String,
    pub name: String,
    pub steam_app_id: Option<u32>,
    /// Local file path or https URL to portrait cover art.
    pub cover: Option<String>,
    pub pid: u32,
    pub exe: String,
    /// `database`, `custom`, `steam` or `lutris`.
    pub source: String,
}

/// A process snapshot: the only input game classification needs.
#[derive(Clone, Debug, Default)]
pub struct ProcInfo {
    pub pid: u32,
    pub comm: String,
    pub exe: Option<String>,
    pub cmdline: Vec<String>,
    /// Only the env keys we care about (see [`INTERESTING_ENV`]).
    pub env: HashMap<String, String>,
}

pub const INTERESTING_ENV: &[&str] = &["SteamAppId", "SteamGameId", "STEAM_COMPAT_APP_ID", "GAME_NAME", "LUTRIS_GAME_UUID"];

pub struct GameDb {
    games: Vec<GameEntry>,
    by_exe: HashMap<String, usize>,
    by_appid: HashMap<u32, usize>,
    cmdline: Vec<(String, usize)>,
    wrappers: HashSet<String>,
    ignore: HashSet<String>,
    /// Bumped whenever entries change so scanners can drop cached verdicts.
    pub generation: u64,
}

/// Lower-case basename, handling both `/` and Windows `\` separators.
pub fn basename(s: &str) -> String {
    let s = s.trim_matches('"');
    let b = s.rsplit(['/', '\\']).next().unwrap_or(s);
    b.to_lowercase()
}

pub fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in name.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// `eldenring.exe` -> `Eldenring`, `hollow_knight.x86_64` -> `Hollow Knight`.
pub fn title_from_exe(exe: &str) -> String {
    let b = basename(exe);
    let stem = b
        .trim_end_matches(".exe")
        .trim_end_matches(".x86_64")
        .trim_end_matches(".bin")
        .trim_end_matches("-win64-shipping");
    stem.split(['_', '-', '.', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl GameDb {
    pub fn builtin() -> Self {
        Self::from_json(BUILTIN_DB).expect("built-in games.json is valid")
    }

    pub fn from_json(json: &str) -> anyhow::Result<Self> {
        let f: DbFile = serde_json::from_str(json)?;
        let mut db = GameDb {
            games: vec![],
            by_exe: HashMap::new(),
            by_appid: HashMap::new(),
            cmdline: vec![],
            wrappers: f.wrappers.iter().map(|s| s.to_lowercase()).collect(),
            ignore: f.ignore.iter().map(|s| s.to_lowercase()).collect(),
            generation: 0,
        };
        for g in f.games {
            db.insert(g);
        }
        Ok(db)
    }

    /// Built-in DB plus the user's custom entries (custom wins on conflicts).
    pub fn with_custom(custom: &[CustomGame]) -> Self {
        let mut db = Self::builtin();
        db.set_custom(custom);
        db
    }

    pub fn set_custom(&mut self, custom: &[CustomGame]) {
        let builtin = Self::builtin();
        let gen = self.generation + 1;
        *self = builtin;
        self.generation = gen;
        for c in custom {
            self.insert(GameEntry {
                name: c.name.clone(),
                executables: vec![c.executable.clone()],
                cmdline: vec![],
                steam_app_id: None,
                custom: true,
            });
        }
    }

    fn insert(&mut self, g: GameEntry) {
        let idx = self.games.len();
        for e in &g.executables {
            let b = basename(e);
            // A user-added binary must never be swallowed by the wrapper list.
            if g.custom {
                self.wrappers.remove(&b);
                self.ignore.remove(&b);
            }
            if let Some(stem) = b.strip_suffix(".exe") {
                self.by_exe.entry(stem.to_string()).or_insert(idx);
            }
            if g.custom {
                self.by_exe.insert(b, idx);
            } else {
                self.by_exe.entry(b).or_insert(idx);
            }
        }
        if let Some(id) = g.steam_app_id {
            self.by_appid.entry(id).or_insert(idx);
        }
        for c in &g.cmdline {
            self.cmdline.push((c.to_lowercase(), idx));
        }
        self.games.push(g);
    }

    pub fn entries(&self) -> &[GameEntry] {
        &self.games
    }

    pub fn is_wrapper(&self, name: &str) -> bool {
        self.wrappers.contains(name)
    }

    fn skip(&self, name: &str) -> bool {
        // Steam Linux Runtime / pressure-vessel helpers come in many names.
        const PREFIXES: &[&str] = &["steam-runtime", "steam-launch", "pressure-vessel", "pv-", "srt-", "steamwebhelper"];
        self.wrappers.contains(name) || self.ignore.contains(name) || PREFIXES.iter().any(|p| name.starts_with(p))
    }

    /// Candidate binary names for a process, most specific first. For Wine
    /// processes the real game is the `.exe` argument, not the preloader.
    fn candidates(p: &ProcInfo) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut push = |s: String| {
            if !s.is_empty() && !out.contains(&s) {
                out.push(s)
            }
        };
        for a in &p.cmdline {
            let low = a.to_lowercase();
            if low.ends_with(".exe") {
                push(basename(a));
            }
        }
        if let Some(e) = &p.exe {
            push(basename(e));
        }
        if let Some(a0) = p.cmdline.first() {
            push(basename(a0));
        }
        push(p.comm.to_lowercase());
        out
    }

    /// Decide whether `p` is a game. Pure function of its inputs so it is
    /// unit-testable without a real `/proc`.
    pub fn classify(&self, p: &ProcInfo, steam: Option<&SteamLibrary>) -> Option<GameInfo> {
        let cands = Self::candidates(p);
        let primary = cands.iter().find(|c| !self.skip(c)).cloned();

        // 1. Exact executable match against DB / custom entries.
        for c in &cands {
            if self.skip(c) {
                continue;
            }
            if let Some(&idx) = self.by_exe.get(c) {
                return Some(self.info_from_entry(idx, p, c, steam));
            }
            // comm is truncated to 15 bytes by the kernel.
            if c.len() == 15 && Some(c) == Some(&p.comm.to_lowercase()) {
                if let Some((_, &idx)) = self.by_exe.iter().find(|(k, _)| k.starts_with(c.as_str())) {
                    return Some(self.info_from_entry(idx, p, c, steam));
                }
            }
        }

        // 2. Command-line substrings (Java games such as Minecraft).
        if !self.cmdline.is_empty() {
            let joined = p.cmdline.join(" ").to_lowercase();
            if let Some((_, idx)) = self.cmdline.iter().find(|(pat, _)| joined.contains(pat.as_str())) {
                let exe = primary.clone().unwrap_or_else(|| p.comm.clone());
                return Some(self.info_from_entry(*idx, p, &exe, steam));
            }
        }

        let primary = primary?;

        // 3. Steam launched it: SteamAppId env + binary lives in steamapps/common.
        let appid = ["SteamAppId", "SteamGameId", "STEAM_COMPAT_APP_ID"]
            .iter()
            .filter_map(|k| p.env.get(*k))
            .filter_map(|v| v.parse::<u64>().ok())
            .find(|v| *v != 0);
        if let Some(appid) = appid {
            let joined = format!("{} {}", p.exe.clone().unwrap_or_default(), p.cmdline.join(" ")).to_lowercase();
            if joined.contains("steamapps/common") || joined.contains("steamapps\\common") {
                // Non-Steam shortcuts get 64-bit ids; only real ids fit u32.
                let real = u32::try_from(appid).ok().filter(|v| *v < 100_000_000);
                if let Some(id) = real {
                    if let Some(&idx) = self.by_appid.get(&id) {
                        return Some(self.info_from_entry(idx, p, &primary, steam));
                    }
                }
                let name = real
                    .and_then(|id| steam.and_then(|s| s.app_name(id)))
                    .unwrap_or_else(|| title_from_exe(&primary));
                return Some(GameInfo {
                    id: slug(&name),
                    cover: real.and_then(|id| steam.map(|s| s.cover(id))),
                    name,
                    steam_app_id: real,
                    pid: p.pid,
                    exe: primary,
                    source: "steam".into(),
                });
            }
        }

        // 4. Lutris exports GAME_NAME to the game process tree.
        if p.env.contains_key("LUTRIS_GAME_UUID") {
            if let Some(name) = p.env.get("GAME_NAME").filter(|n| !n.is_empty()) {
                return Some(GameInfo {
                    id: slug(name),
                    name: name.clone(),
                    steam_app_id: None,
                    cover: None,
                    pid: p.pid,
                    exe: primary,
                    source: "lutris".into(),
                });
            }
        }
        None
    }

    fn info_from_entry(&self, idx: usize, p: &ProcInfo, exe: &str, steam: Option<&SteamLibrary>) -> GameInfo {
        let g = &self.games[idx];
        GameInfo {
            id: slug(&g.name),
            name: g.name.clone(),
            steam_app_id: g.steam_app_id,
            cover: g.steam_app_id.and_then(|id| steam.map(|s| s.cover(id))),
            pid: p.pid,
            exe: exe.to_string(),
            source: if g.custom { "custom" } else { "database" }.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(comm: &str, exe: &str, args: &[&str], env: &[(&str, &str)]) -> ProcInfo {
        ProcInfo {
            pid: 42,
            comm: comm.into(),
            exe: Some(exe.into()),
            cmdline: args.iter().map(|s| s.to_string()).collect(),
            env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        }
    }

    #[test]
    fn native_binary() {
        let db = GameDb::builtin();
        let p = proc("cs2", "/home/u/.steam/steamapps/common/Counter-Strike Global Offensive/game/bin/linuxsteamrt64/cs2", &["cs2", "-steam"], &[]);
        let g = db.classify(&p, None).unwrap();
        assert_eq!(g.name, "Counter-Strike 2");
        assert_eq!(g.steam_app_id, Some(730));
        assert_eq!(g.id, "counter-strike-2");
    }

    #[test]
    fn proton_exe_behind_preloader() {
        let db = GameDb::builtin();
        let p = proc(
            "eldenring.exe",
            "/home/u/.steam/steam/steamapps/common/Proton 9.0/files/bin/wine64-preloader",
            &["Z:\\home\\u\\.steam\\steam\\steamapps\\common\\ELDEN RING\\Game\\eldenring.exe"],
            &[("SteamAppId", "1245620")],
        );
        let g = db.classify(&p, None).unwrap();
        assert_eq!(g.name, "Elden Ring");
        assert_eq!(g.exe, "eldenring.exe");
    }

    #[test]
    fn wrappers_are_not_games() {
        let db = GameDb::builtin();
        for (comm, exe) in [("wineserver", "/usr/bin/wineserver"), ("gamescope", "/usr/bin/gamescope"), ("reaper", "/home/u/.steam/ubuntu12_32/reaper")] {
            let p = proc(comm, exe, &[exe], &[("SteamAppId", "1245620")]);
            assert!(db.classify(&p, None).is_none(), "{comm} should be ignored");
        }
        let p = proc("explorer.exe", "/x/wine64-preloader", &["C:\\windows\\explorer.exe"], &[("SteamAppId", "1245620")]);
        assert!(db.classify(&p, None).is_none());
    }

    #[test]
    fn unknown_steam_game_via_env() {
        let db = GameDb::builtin();
        let p = proc(
            "MyIndie.exe",
            "/x/wine64-preloader",
            &["Z:\\home\\u\\.local\\share\\Steam\\steamapps\\common\\My Indie\\MyIndie.exe"],
            &[("SteamAppId", "1234567")],
        );
        let g = db.classify(&p, None).unwrap();
        assert_eq!(g.source, "steam");
        assert_eq!(g.steam_app_id, Some(1234567));
        assert_eq!(g.name, "Myindie");
    }

    #[test]
    fn steam_runtime_helpers_are_not_games() {
        let db = GameDb::builtin();
        for (comm, exe) in [("steam-runtime-l", "/home/u/.local/share/Steam/steamrt64/pv-runtime/steam-runtime-steamrt/bin/steam-runtime-launch-client"),
                            ("pv-adverb", "/usr/lib/pressure-vessel/from-host/libexec/steam-runtime-tools-0/pv-adverb")] {
            let p = proc(comm, exe, &[exe, "--", "/home/u/.local/share/Steam/steamapps/common/assettocorsa/AssettoCorsa.exe"], &[("SteamAppId", "244210")]);
            let g = db.classify(&p, None);
            // falls through to the .exe argument, never the helper itself
            assert!(g.as_ref().map(|g| g.exe == "assettocorsa.exe").unwrap_or(true), "{comm} -> {g:?}");
        }
    }

    #[test]
    fn steam_env_outside_steamapps_is_ignored() {
        // e.g. a helper script inheriting the env
        let db = GameDb::builtin();
        let p = proc("helper", "/usr/bin/helper", &["helper"], &[("SteamAppId", "1234567")]);
        assert!(db.classify(&p, None).is_none());
    }

    #[test]
    fn custom_games_and_cmdline() {
        let mut db = GameDb::builtin();
        db.set_custom(&[CustomGame { name: "My Game".into(), executable: "/opt/mygame/MyGame.x86_64".into() }]);
        assert_eq!(db.generation, 1);
        let p = proc("MyGame.x86_64", "/opt/mygame/MyGame.x86_64", &["./MyGame.x86_64"], &[]);
        let g = db.classify(&p, None).unwrap();
        assert_eq!((g.name.as_str(), g.source.as_str()), ("My Game", "custom"));

        let mc = proc("java", "/usr/lib/jvm/java-21/bin/java", &["java", "-Xmx4G", "net.minecraft.client.main.Main"], &[]);
        assert_eq!(db.classify(&mc, None).unwrap().name, "Minecraft");
    }

    #[test]
    fn lutris_env() {
        let db = GameDb::builtin();
        let p = proc("Game.exe", "/x/wine64-preloader", &["C:\\Games\\Foo\\Game.exe"], &[("GAME_NAME", "Foo Bar"), ("LUTRIS_GAME_UUID", "abc")]);
        let g = db.classify(&p, None).unwrap();
        assert_eq!((g.name.as_str(), g.source.as_str()), ("Foo Bar", "lutris"));
    }

    #[test]
    fn helpers() {
        assert_eq!(basename("C:\\Games\\X\\Foo.EXE"), "foo.exe");
        assert_eq!(slug("Baldur's Gate 3"), "baldur-s-gate-3");
        assert_eq!(title_from_exe("hollow_knight.x86_64"), "Hollow Knight");
    }
}
