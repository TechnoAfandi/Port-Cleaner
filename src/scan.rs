//! Detection of port / launcher folders and classification of their contents.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use walkdir::WalkDir;

/// Xbox title id of the game. Every victory/larp-derived runner writes `data/7952987A`.
pub const TITLE_ID: &str = "7952987a";
const GAME_EXE: &str = "game_scarlett_master.exe";

/// Folder-name substrings that identify a launcher/port data folder (profile folders only).
const NAME_KEYWORDS: &[&str] = &[
    "victory", "larp", "vodka", "foxhound", "gimzzy", "americaslauncher", "darner", "bogdy",
    "klbf", "meerab", "gta6", "gtavi", "doomsday", "cool_fox", "vilauncher", "grand theft auto vi",
];
/// Short/common words: only matched as a whole token (`dev.tshado.leila`, `beer-0.12`).
const TOKEN_KEYWORDS: &[&str] = &["leila", "beer"];
/// Exe stems that identify a port/launcher (`victory-amd.exe`, `larp-znver5.exe`, ...).
const EXE_PREFIXES: &[&str] = &[
    "victory", "larp", "vodka", "foxhound", "gimzzylarp", "gimzzy", "americaslauncher",
    "darner", "leila", "bogdy", "klbf", "doomsday", "beer", "cool_fox", "vilauncher",
];
const EXE_CONTAINS: &[&str] = &["gta vi", "gtavi", "gta6"];
/// Directory names that make up a shader/pipeline cache tree.
const CACHE_SIG: &[&str] = &["pipelines", "shaders", "dstorage", "dxcache"];
/// Never treated as candidates.
const EXCLUDE_NAMES: &[&str] = &["portcleaner backups", "rockstar games"];
const EXCLUDE_PREFIX: &[&str] = &["remember-"];
/// Big vendor folders in AppData that are never port data — skipped for the deep content check.
const VENDOR_SKIP: &[&str] = &[
    "microsoft", "packages", "google", "mozilla", "nvidia", "nvidia corporation", "amd", "intel",
    "temp", "d3dscache", "crashdumps", "connecteddevicesplatform", "comms", "publishers",
    "virtualstore", "discord", "spotify", "steam", "epic games", "unrealengine", "jetbrains",
    "code", "npm-cache", "pip", "yarn", "programs", "rockstar games",
];
/// Folders the whole-drive walk never enters.
const WALK_SKIP: &[&str] = &[
    "$recycle.bin", "system volume information", "windowsapps", "winsxs", "node_modules", ".git",
    "portcleaner backups",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cat {
    Save = 0,
    Settings = 1,
    Cache = 2,
    Program = 3,
    Protected = 4,
}

impl Cat {
    pub const ALL: [Cat; 5] = [Cat::Save, Cat::Settings, Cat::Cache, Cat::Program, Cat::Protected];
    pub fn label(self) -> &'static str {
        match self {
            Cat::Save => "Saves",
            Cat::Settings => "Settings",
            Cat::Cache => "Cache / pipelines / logs",
            Cat::Program => "Program files",
            Cat::Protected => "Game files (protected)",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Data folder in AppData / Saved Games / Documents.
    Profile,
    /// A port or launcher's own folder (where the exe lives).
    PortFolder,
    /// The game install itself; only port-written data inside it is touched.
    GameData,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Profile => "App data",
            Kind::PortFolder => "Port / launcher folder",
            Kind::GameData => "Game folder (port data only)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub cat: Cat,
    pub size: u64,
    pub is_dir: bool,
}

#[derive(Clone, Debug)]
pub struct Install {
    pub name: String,
    pub root: PathBuf,
    pub kind: Kind,
    pub reason: String,
    pub entries: Vec<Entry>,
    pub sizes: [u64; 5],
}

impl Install {
    pub fn total(&self) -> u64 {
        self.sizes.iter().sum()
    }
    pub fn size_of(&self, c: Cat) -> u64 {
        self.sizes[c as usize]
    }
}

pub enum ScanMsg {
    Progress(String),
    Done(Vec<Install>),
    Error(String),
}

// ---------------------------------------------------------------- helpers

fn lname(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn ext_of(name: &str) -> &str {
    name.rsplit_once('.').map(|(_, e)| e).unwrap_or("")
}

fn tokens(name: &str) -> impl Iterator<Item = &str> {
    name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|t| !t.is_empty())
}

fn excluded(name: &str) -> bool {
    EXCLUDE_NAMES.contains(&name) || EXCLUDE_PREFIX.iter().any(|p| name.starts_with(p))
}

pub fn name_matches(name: &str) -> bool {
    let name = name.to_lowercase();
    if excluded(&name) {
        return false;
    }
    NAME_KEYWORDS.iter().any(|k| name.contains(k))
        || tokens(&name).any(|t| TOKEN_KEYWORDS.contains(&t))
}

fn is_port_exe(file_lower: &str) -> bool {
    let Some(stem) = file_lower.strip_suffix(".exe") else { return false };
    // A downloaded installer says nothing about the folder it sits in (Desktop, Downloads...).
    if ["setup", "install", "uninstall", "update", "patch"].iter().any(|k| stem.contains(k)) {
        return false;
    }
    let prefixed = EXE_PREFIXES.iter().any(|k| {
        stem.starts_with(k)
            && stem[k.len()..].chars().next().map_or(true, |c| !c.is_ascii_alphabetic())
    });
    prefixed || EXE_CONTAINS.iter().any(|k| stem.contains(k))
}

fn is_cache_name(n: &str) -> bool {
    n == "cache" || n == "caches" || n.starts_with("cache-") || n.starts_with("cache_")
        || n.ends_with("-cache") || n.ends_with("_cache")
}

fn is_game_install(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(GAME_EXE)))
        .unwrap_or(false)
}

/// Folders that must never become a deletion root by themselves.
fn unsafe_root(p: &Path) -> bool {
    if p.components().count() <= 2 {
        return true; // drive root or one level below (C:\Users, D:\Games)
    }
    let n = lname(p);
    const BAD: &[&str] = &[
        "users", "appdata", "local", "roaming", "locallow", "documents", "saved games",
        "downloads", "desktop", "program files", "program files (x86)", "windows", "temp",
        "programs", "programdata", "games",
    ];
    if BAD.contains(&n.as_str()) {
        return true;
    }
    if let Some(home) = home_dir() {
        if p == home {
            return true;
        }
    }
    false
}

/// A folder with an unrelated name and lots of top-level items is a user's general folder
/// (Desktop\Stuff, D:\Downloads...) that merely contains a port — never offer it whole.
fn looks_general(p: &Path) -> bool {
    if is_game_install(p) || name_matches(&lname(p)) {
        return false;
    }
    fs::read_dir(p).map(|rd| rd.count() > 60).unwrap_or(false)
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

fn env_dir(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_dir())
}

// ---------------------------------------------------------------- detection

/// Collects evidence while walking and turns it into candidate roots.
#[derive(Default)]
struct Detector {
    roots: HashMap<PathBuf, String>,
    cache_parents: HashMap<PathBuf, u32>,
}

impl Detector {
    fn add(&mut self, root: PathBuf, fallback: &Path, reason: String) {
        let root = if unsafe_root(&root) { fallback.to_path_buf() } else { root };
        if unsafe_root(&root) || excluded(&lname(&root)) || looks_general(&root) {
            return;
        }
        self.roots.entry(root).or_insert(reason);
    }

    /// Returns true when the walker should not descend into this directory.
    fn visit(&mut self, path: &Path, is_dir: bool) -> bool {
        let name = lname(path);
        let Some(parent) = path.parent() else { return false };
        if is_dir {
            if name == TITLE_ID {
                let pn = lname(parent);
                let root = if pn == "data" || pn.ends_with("-data") {
                    parent.parent().unwrap_or(parent).to_path_buf()
                } else {
                    parent.to_path_buf()
                };
                self.add(root, parent, "contains game save data (7952987A)".into());
                return true;
            }
            if CACHE_SIG.contains(&name.as_str()) {
                *self.cache_parents.entry(parent.to_path_buf()).or_insert(0) += 1;
                return true;
            }
            false
        } else {
            if name == GAME_EXE {
                self.add(parent.to_path_buf(), parent, "game install".into());
            } else if is_port_exe(&name) {
                let mut root = parent.to_path_buf();
                while matches!(lname(&root).as_str(), "bin" | "release" | "debug" | "target" | "x64") {
                    match root.parent() {
                        Some(p) => root = p.to_path_buf(),
                        None => break,
                    }
                }
                let shown = path.file_name().unwrap().to_string_lossy().to_string();
                self.add(root, parent, format!("contains {shown}"));
            }
            false
        }
    }

    fn finish(mut self) -> HashMap<PathBuf, String> {
        for (dir, count) in std::mem::take(&mut self.cache_parents) {
            if count < 2 {
                continue;
            }
            let root = if is_cache_name(&lname(&dir)) {
                dir.parent().unwrap_or(&dir).to_path_buf()
            } else {
                dir.clone()
            };
            self.add(root, &dir, "shader / pipeline cache".into());
        }
        self.roots
    }
}

fn walk_into(det: &mut Detector, dir: &Path, max_depth: usize) {
    let mut it = WalkDir::new(dir).min_depth(1).max_depth(max_depth).into_iter();
    while let Some(Ok(e)) = it.next() {
        if det.visit(e.path(), e.file_type().is_dir()) && e.file_type().is_dir() {
            it.skip_current_dir();
        }
    }
}

/// Parse "C", "C:", "C:\" or any folder path into a scan root.
pub fn parse_target(input: &str) -> Result<PathBuf, String> {
    let s = input.trim().trim_matches('"');
    if s.is_empty() {
        return Err("Enter a drive letter (e.g. C) or a folder path.".into());
    }
    let p = if s.len() == 1 && s.chars().all(|c| c.is_ascii_alphabetic()) {
        PathBuf::from(format!("{}:\\", s.to_ascii_uppercase()))
    } else if s.len() == 2 && s.ends_with(':') {
        PathBuf::from(format!("{}\\", s.to_ascii_uppercase()))
    } else {
        PathBuf::from(s)
    };
    if p.is_dir() {
        Ok(p)
    } else {
        Err(format!("'{}' does not exist or is not a folder.", p.display()))
    }
}

pub fn scan(target: PathBuf, deep: bool, tx: Sender<ScanMsg>) {
    let mut det = Detector::default();
    let mut named: HashMap<PathBuf, String> = HashMap::new();
    let target_s = target.to_string_lossy().to_lowercase();

    // 1. Quick scan of the places ports write to (only if they live on the chosen drive/folder).
    //    (path, match folder names?, collapse multiple hits to the top folder?, evidence depth)
    let home = home_dir();
    let local = env_dir("LOCALAPPDATA");
    let mut quick: Vec<(PathBuf, bool, bool, usize)> = Vec::new();
    if let Some(l) = &local {
        quick.push((l.clone(), true, true, 4));
        quick.push((l.join("Programs"), true, true, 4));
    }
    if let Some(r) = env_dir("APPDATA") {
        quick.push((r, true, true, 4));
    }
    if let Some(h) = &home {
        quick.push((h.join("AppData").join("LocalLow"), true, true, 4));
        quick.push((h.join("Saved Games"), true, true, 4));
        quick.push((h.join("Documents"), true, false, 4));
        // Where people extract ports and the game: evidence only, names are too unreliable here.
        quick.push((h.join("Downloads"), false, false, 5));
        quick.push((h.join("Desktop"), false, false, 5));
    }
    quick.retain(|(p, ..)| p.is_dir());
    let profile_roots: Vec<PathBuf> = quick.iter().filter(|q| q.1).map(|q| q.0.clone()).collect();

    let on_target = |p: &Path| {
        // Only when the whole profile folder is inside what the user asked to scan.
        p.to_string_lossy().to_lowercase().starts_with(&target_s)
    };
    let appdata_dir = home.as_ref().map(|h| h.join("AppData"));
    let scan_profile = quick.iter().any(|q| on_target(&q.0));

    if scan_profile {
        for (root, by_name, collapse, depth) in &quick {
            let _ = tx.send(ScanMsg::Progress(format!("Checking {}", root.display())));
            let Ok(rd) = fs::read_dir(root) else { continue };
            for e in rd.flatten() {
                if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    continue;
                }
                let p = e.path();
                let n = lname(&p);
                if *by_name && name_matches(&n) {
                    named.insert(p, "folder name matches a known port/launcher".into());
                } else if !VENDOR_SKIP.contains(&n.as_str()) && !excluded(&n) {
                    // Unknown folder: look inside for evidence of a port.
                    let mut sub = Detector::default();
                    walk_into(&mut sub, &p, *depth);
                    let hits = sub.finish();
                    if *collapse && hits.len() > 1 {
                        // Several hits inside one AppData folder = it is that launcher's own folder.
                        let mut why: Vec<String> = hits.into_values().collect();
                        why.sort();
                        why.dedup();
                        named.insert(p, why.join(", "));
                    } else {
                        for (r, why) in hits {
                            let r = if r.starts_with(&p) { r } else { p.clone() };
                            named.entry(r).or_insert(why);
                        }
                    }
                }
            }
        }
        // Temp: name match only (files too, e.g. leftover installer scripts).
        if let Some(t) = local.as_ref().map(|l| l.join("Temp")).filter(|t| t.is_dir()) {
            if let Ok(rd) = fs::read_dir(&t) {
                for e in rd.flatten() {
                    let p = e.path();
                    if name_matches(&lname(&p)) {
                        named.insert(p, "temporary files of a port/launcher".into());
                    }
                }
            }
        }
    }

    // 2. Whole-drive / folder walk.
    if deep || !scan_profile {
        let mut it = WalkDir::new(&target).into_iter();
        let mut n = 0usize;
        while let Some(res) = it.next() {
            let Ok(e) = res else { continue };
            let is_dir = e.file_type().is_dir();
            if is_dir {
                n += 1;
                if n % 2000 == 0 {
                    let _ = tx.send(ScanMsg::Progress(format!("Scanned {n} folders… {}", e.path().display())));
                }
                let name = lname(e.path());
                let at_drive_root = e.depth() == 1 && target.parent().is_none();
                if (e.depth() > 0 && WALK_SKIP.contains(&name.as_str()))
                    || (at_drive_root && name == "windows")
                    || (scan_profile && appdata_dir.as_deref() == Some(e.path()))
                {
                    it.skip_current_dir();
                    continue;
                }
            }
            if det.visit(e.path(), is_dir) && is_dir {
                it.skip_current_dir();
            }
        }
    }

    let mut found = det.finish();
    for (k, v) in named {
        found.insert(k, v);
    }
    // Never report anything outside the folder the user asked for.
    let found: HashMap<PathBuf, String> = found
        .into_iter()
        .map(|(p, r)| if p.starts_with(&target) || unsafe_root(&target) { (p, r) } else { (target.clone(), r) })
        .filter(|(p, _)| p.starts_with(&target))
        .collect();

    // 3. Dedupe: drop roots nested inside another (non-game) root.
    let mut roots: Vec<(PathBuf, String, bool)> = found
        .into_iter()
        .map(|(p, r)| {
            let g = is_game_install(&p);
            (p, r, g)
        })
        .collect();
    roots.sort_by_key(|(p, _, _)| p.components().count());
    let mut kept: Vec<(PathBuf, String, bool)> = Vec::new();
    for (p, r, g) in roots {
        let swallowed = kept.iter().any(|(k, _, kg)| {
            p != *k
                && p.starts_with(k)
                && (!kg || p.starts_with(k.join("data")) || p.starts_with(k.join("saves")))
        });
        if !swallowed && !kept.iter().any(|(k, _, _)| *k == p) {
            kept.push((p, r, g));
        }
    }

    // 4. Classify contents.
    let mut installs = Vec::new();
    for (root, reason, game) in kept {
        let _ = tx.send(ScanMsg::Progress(format!("Measuring {}", root.display())));
        let in_profile = home.as_ref().map_or(false, |h| root.starts_with(h.join("AppData")))
            || profile_roots.iter().any(|pr| root.starts_with(pr) && !pr.ends_with("Programs"));
        let reason = if game { "game install — only port-written saves/cache inside it are touched".to_string() } else { reason };
        let kind = if game {
            Kind::GameData
        } else if in_profile {
            Kind::Profile
        } else {
            Kind::PortFolder
        };
        let mut entries = Vec::new();
        if kind == Kind::GameData {
            classify_game(&root, &mut entries);
        } else if root.is_file() {
            let size = fs::metadata(&root).map(|m| m.len()).unwrap_or(0);
            entries.push(Entry { path: root.clone(), cat: Cat::Cache, size, is_dir: false });
        } else {
            classify_dir(&root, "", &mut entries);
        }
        let mut sizes = [0u64; 5];
        for e in &entries {
            sizes[e.cat as usize] += e.size;
        }
        if kind == Kind::GameData && entries.iter().all(|e| e.cat == Cat::Protected) {
            continue; // game folder with no port data in it
        }
        let name = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| root.display().to_string());
        installs.push(Install { name, root, kind, reason, entries, sizes });
    }
    installs.sort_by(|a, b| b.total().cmp(&a.total()));
    let _ = tx.send(ScanMsg::Done(installs));
}

// ---------------------------------------------------------------- classification

fn save_dir(name: &str, parent: &str) -> bool {
    matches!(name, "saves" | "save" | "savegames" | "savedata" | "save-backups" | "savebackups")
        || name.starts_with("saves-backup")
        || name.contains("save-backup")
        || name.ends_with("-saves")
        || name.ends_with("_saves")
        || is_xbox_user_dir(name)
        || (name == "storage" && parent == TITLE_ID)
}

/// Xbox user save container, e.g. `0009000000000001`.
fn is_xbox_user_dir(name: &str) -> bool {
    name.len() == 16 && name.starts_with("0009") && name.chars().all(|c| c.is_ascii_hexdigit())
}

fn cache_dir(name: &str) -> bool {
    matches!(
        name,
        "pipelines" | "shaders" | "shadercache" | "dstorage" | "dxcache" | "cpu-mirrors"
            | "gpupersistentcache" | "grshadercache" | "ebwebview" | "webview" | "webview2data"
            | "crashpad" | "logs" | "log" | "temp" | "tmp" | "downloads" | "crashlogs" | "covers"
    ) || is_cache_name(name)
        || name.starts_with("amd-preload")
        || name.starts_with("run_")
}

fn settings_dir(name: &str) -> bool {
    matches!(name, "profiles" | "nv-profile" | "settings")
}

fn file_cat(name: &str, size: u64) -> Cat {
    let ext = ext_of(name);
    if matches!(ext, "sav" | "save") || name.starts_with("savegame") {
        return Cat::Save;
    }
    if matches!(ext, "log" | "dmp" | "mdmp" | "lock" | "pma" | "tmp" | "etl" | "pipelinecache" | "shadercache" | "foz")
        || name.contains(".log.")
        || ((name.contains("pipeline") || name.contains("shader")) && ext == "bin")
    {
        return Cat::Cache;
    }
    let doc = name.starts_with("readme") || name.starts_with("license") || name.starts_with("changelog")
        || name.starts_with("build") || name.contains("license");
    if !doc
        && (matches!(ext, "ini" | "json" | "cfg" | "toml" | "yaml" | "yml" | "conf" | "bak")
            || name.contains(".json.")
            || name.contains(".ini.")
            || (ext == "txt" && size < 64 * 1024))
    {
        return Cat::Settings;
    }
    Cat::Program
}

/// Size of a directory and whether it hides save data (then it must not be bulk-classified).
fn dir_stats(p: &Path) -> (u64, bool) {
    let mut size = 0;
    let mut has_save = false;
    for e in WalkDir::new(p).min_depth(1).into_iter().flatten() {
        if e.file_type().is_dir() {
            let n = lname(e.path());
            if n == TITLE_ID || save_dir(&n, "") {
                has_save = true;
            }
        } else if let Ok(m) = e.metadata() {
            size += m.len();
        }
    }
    (size, has_save)
}

fn classify_dir(dir: &Path, parent_name: &str, out: &mut Vec<Entry>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let my_name = lname(dir);
    let _ = parent_name;
    for e in rd.flatten() {
        let p = e.path();
        let name = lname(&p);
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            let bulk = if save_dir(&name, &my_name) {
                Some(Cat::Save)
            } else if cache_dir(&name) {
                Some(Cat::Cache)
            } else if settings_dir(&name) {
                Some(Cat::Settings)
            } else {
                None
            };
            match bulk {
                Some(Cat::Save) => {
                    let (size, _) = dir_stats(&p);
                    out.push(Entry { path: p, cat: Cat::Save, size, is_dir: true });
                }
                Some(cat) => {
                    let (size, has_save) = dir_stats(&p);
                    if has_save {
                        classify_dir(&p, &my_name, out); // never bulk-delete something holding saves
                    } else {
                        out.push(Entry { path: p, cat, size, is_dir: true });
                    }
                }
                None => classify_dir(&p, &my_name, out),
            }
        } else {
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            let cat = file_cat(&name, size);
            out.push(Entry { path: p, cat, size, is_dir: false });
        }
    }
}

/// Inside the game install, only port-written data is considered; game files are protected.
fn classify_game(root: &Path, out: &mut Vec<Entry>) {
    let saves = root.join("saves");
    if saves.is_dir() {
        let (size, _) = dir_stats(&saves);
        out.push(Entry { path: saves, cat: Cat::Save, size, is_dir: true });
    }
    let data = root.join("data");
    let Ok(rd) = fs::read_dir(&data) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = lname(&p);
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir && name == TITLE_ID {
            classify_dir(&p, "data", out);
        } else if is_dir && name.contains("save-backup") {
            let (size, _) = dir_stats(&p);
            out.push(Entry { path: p, cat: Cat::Save, size, is_dir: true });
        } else {
            let size = if is_dir { dir_stats(&p).0 } else { e.metadata().map(|m| m.len()).unwrap_or(0) };
            out.push(Entry { path: p, cat: Cat::Protected, size, is_dir });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for n in ["VIctoryBogdy", "CNF-Larp-AMD", "app.skuza.vodka", "dev.tshado.leila", "Leila",
                  "GimzzyLarp", "KLBF Lab", "AmericasLauncher", "darner", "foxhound", "Meerab", "GTA6Arabic"] {
            assert!(name_matches(n), "{n}");
        }
        for n in ["Rockstar Games", "Microsoft", "OptiscalerClient", "Firefox", "Beerbox",
                  "remember-config-cache-v2-vodka", "PortCleaner Backups"] {
            assert!(!name_matches(n), "{n}");
        }
    }

    #[test]
    fn exes() {
        for n in ["victory.exe", "victory-amd.exe", "larp-znver5.exe", "vodka-launcher.exe", "darner 12.03.03.exe",
                  "gimzzylarp.exe", "klbf lab.exe", "beer.exe", "foxhound.exe", "leila.exe", "doomsday-launcher.exe"] {
            assert!(is_port_exe(n), "{n}");
        }
        for n in ["victorious.exe", "larpgame.exe", "explorer.exe", "beers.exe", "firefox.exe",
                  "vilauncher_2.2.0_x64-setup.exe", "victory-uninstall.exe"] {
            assert!(!is_port_exe(n), "{n}");
        }
    }

    #[test]
    fn categories() {
        assert_eq!(file_cat("settings.ini", 100), Cat::Settings);
        assert_eq!(file_cat("crashes.log", 100), Cat::Cache);
        assert_eq!(file_cat("rtxmfg-vodka.previous.log", 100), Cat::Cache);
        assert_eq!(file_cat("known-pipelines.bin", 100), Cat::Cache);
        assert_eq!(file_cat("larp.exe", 100), Cat::Program);
        assert_eq!(file_cat("readme.txt", 100), Cat::Program);
        assert!(save_dir("storage", TITLE_ID));
        assert!(!save_dir("storage", "ebwebview"));
        assert!(save_dir("saves-backup-v1-1797280897262933300", TITLE_ID));
        assert!(cache_dir("cache-v06") && cache_dir("bogdy-cache") && cache_dir("pipelines"));
    }
}
