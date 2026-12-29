//! Executes the chosen cleanup for each install.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{SystemTime, UNIX_EPOCH};

use walkdir::WalkDir;

use crate::scan::{home_dir, Cat, Install, Kind};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Keep,
    /// Keep saves + settings + program; delete cache, pipelines, shaders, logs.
    CacheOnly,
    /// Keep only the saves.
    KeepSaves,
    /// Remove everything.
    All,
}

impl Mode {
    pub fn deletes(self, c: Cat) -> bool {
        match self {
            Mode::Keep => false,
            Mode::CacheOnly => c == Cat::Cache,
            Mode::KeepSaves => matches!(c, Cat::Cache | Cat::Settings | Cat::Program),
            Mode::All => c != Cat::Protected,
        }
    }
    pub fn freed(self, i: &Install) -> u64 {
        Cat::ALL.iter().filter(|c| self.deletes(**c)).map(|c| i.size_of(*c)).sum()
    }
    pub fn verb(self, kind: Kind) -> &'static str {
        match (self, kind) {
            (Mode::Keep, _) => "Keep",
            (Mode::CacheOnly, _) => "Delete cache only (keep saves + settings)",
            (Mode::KeepSaves, _) => "Delete all but saves",
            (Mode::All, Kind::GameData) => "Delete all port data (game files untouched)",
            (Mode::All, _) => "Delete everything",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Options {
    pub backup_saves: bool,
    pub recycle_bin: bool,
}

pub struct Job {
    pub install: Install,
    pub mode: Mode,
}

#[derive(Default, Clone)]
pub struct Report {
    pub freed: u64,
    pub removed: usize,
    pub errors: Vec<String>,
    pub backup_dir: Option<PathBuf>,
}

pub enum CleanMsg {
    Progress { done: usize, total: usize, current: String },
    Done(Report),
}

pub fn run(jobs: Vec<Job>, opts: Options, tx: Sender<CleanMsg>) {
    let mut rep = Report::default();
    let stamp = timestamp();
    let backup_base = home_dir().map(|h| h.join("Documents").join("PortCleaner Backups").join(&stamp));

    let total: usize = jobs.iter().map(|j| j.install.entries.len()).sum::<usize>().max(1);
    let mut done = 0usize;

    for job in &jobs {
        let inst = &job.install;
        if job.mode == Mode::Keep {
            continue;
        }

        // Back up saves before anything that destroys them.
        if job.mode == Mode::All && opts.backup_saves && inst.size_of(Cat::Save) > 0 {
            if let Some(base) = &backup_base {
                let dest_root = base.join(sanitize(&inst.name));
                for e in inst.entries.iter().filter(|e| e.cat == Cat::Save) {
                    let rel = e.path.strip_prefix(&inst.root).unwrap_or(&e.path);
                    let dest = dest_root.join(rel);
                    if let Err(err) = copy_any(&e.path, &dest) {
                        rep.errors.push(format!("Backup failed for {}: {err} — skipped deleting this item", e.path.display()));
                    }
                }
                rep.backup_dir = Some(base.clone());
            }
        }
        let backup_failed = rep.errors.iter().any(|m| m.starts_with("Backup failed") && m.contains(&inst.root.display().to_string()));

        // Whole-folder removal is cleaner (no empty folder skeleton left behind).
        if job.mode == Mode::All && inst.kind != Kind::GameData && !backup_failed {
            let _ = tx.send(CleanMsg::Progress { done, total, current: inst.root.display().to_string() });
            match remove(&inst.root, opts.recycle_bin) {
                Ok(()) => {
                    rep.freed += inst.total();
                    rep.removed += 1;
                }
                Err(err) => {
                    rep.errors.push(format!("{}: {err}", inst.root.display()));
                    // Fall back to item-by-item so whatever is unlocked still goes.
                    delete_items(inst, job.mode, opts, &tx, &mut done, total, &mut rep);
                }
            }
            done += inst.entries.len();
            continue;
        }

        let mode = if backup_failed { Mode::KeepSaves } else { job.mode };
        delete_items(inst, mode, opts, &tx, &mut done, total, &mut rep);
        if mode == Mode::KeepSaves || mode == Mode::All {
            prune_empty(&inst.root);
        }
    }
    let _ = tx.send(CleanMsg::Done(rep));
}

fn delete_items(inst: &Install, mode: Mode, opts: Options, tx: &Sender<CleanMsg>, done: &mut usize, total: usize, rep: &mut Report) {
    for e in &inst.entries {
        *done += 1;
        if !mode.deletes(e.cat) || !e.path.exists() {
            continue;
        }
        if *done % 25 == 0 || e.is_dir {
            let _ = tx.send(CleanMsg::Progress { done: *done, total, current: e.path.display().to_string() });
        }
        match remove(&e.path, opts.recycle_bin) {
            Ok(()) => {
                rep.freed += e.size;
                rep.removed += 1;
            }
            Err(err) => rep.errors.push(format!("{}: {err}", e.path.display())),
        }
    }
}

fn remove(p: &Path, recycle: bool) -> io::Result<()> {
    if recycle {
        return trash::delete(p).map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()));
    }
    let first = if p.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) };
    match first {
        Ok(()) => Ok(()),
        Err(_) => {
            // Usually read-only files: clear the flag and retry once.
            clear_readonly(p);
            if p.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) }
        }
    }
}

fn clear_readonly(p: &Path) {
    for e in WalkDir::new(p).into_iter().flatten() {
        if let Ok(m) = e.metadata() {
            let mut perm = m.permissions();
            if perm.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                perm.set_readonly(false);
                let _ = fs::set_permissions(e.path(), perm);
            }
        }
    }
}

fn prune_empty(root: &Path) {
    for e in WalkDir::new(root).min_depth(1).contents_first(true).into_iter().flatten() {
        if e.file_type().is_dir() {
            let _ = fs::remove_dir(e.path()); // fails (harmlessly) when not empty
        }
    }
}

fn copy_any(src: &Path, dest: &Path) -> io::Result<()> {
    if src.is_dir() {
        for e in WalkDir::new(src) {
            let e = e.map_err(io::Error::other)?;
            let rel = e.path().strip_prefix(src).unwrap();
            let target = dest.join(rel);
            if e.file_type().is_dir() {
                fs::create_dir_all(&target)?;
            } else {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(e.path(), &target)?;
            }
        }
        Ok(())
    } else {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dest).map(|_| ())
    }
}

fn sanitize(s: &str) -> String {
    s.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect()
}

/// UTC timestamp `YYYY-MM-DD_HH-MM-SS` without extra dependencies.
fn timestamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}_{:02}-{:02}-{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn human(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", U[i]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{scan, ScanMsg};
    use std::sync::mpsc::channel;

    fn touch(p: &Path, bytes: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![b'x'; bytes]).unwrap();
    }

    fn sandbox(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("portcleaner-test-{tag}"));
        let _ = fs::remove_dir_all(&root);
        let port = root.join("fakeport");
        touch(&port.join("victory.exe"), 100);
        touch(&port.join("settings.ini"), 10);
        touch(&port.join("bin/larp.exe"), 100);
        touch(&port.join("data/7952987A/saves/0009000000000001/slot1"), 50);
        touch(&port.join("data/7952987A/settings.ini"), 10);
        touch(&port.join("cache/pipelines/p.bin"), 1000);
        touch(&port.join("cache/shaders/00/s.bin"), 1000);
        touch(&port.join("logs/run.log"), 20);
        let game = root.join("game");
        touch(&game.join("game_scarlett_master.exe"), 100);
        touch(&game.join("common.rpf"), 500);
        touch(&game.join("data/ttdb/graphics/x.ttpf"), 500);
        touch(&game.join("data/7952987A/saves/a"), 50);
        touch(&game.join("data/7952987A/temp/t"), 300);
        touch(&game.join("data/7952987A/settings.ini"), 10);
        root
    }

    fn scan_dir(root: &Path) -> Vec<Install> {
        let (tx, rx) = channel();
        scan(root.to_path_buf(), false, tx);
        for m in rx {
            if let ScanMsg::Done(v) = m {
                return v;
            }
        }
        unreachable!()
    }

    fn clean(root: &Path, mode: Mode) {
        let installs = scan_dir(root);
        assert_eq!(installs.len(), 2, "{:?}", installs.iter().map(|i| &i.root).collect::<Vec<_>>());
        let jobs = installs.into_iter().map(|install| Job { install, mode }).collect();
        let (tx, rx) = channel();
        run(jobs, Options { backup_saves: false, recycle_bin: false }, tx);
        for m in rx {
            if let CleanMsg::Done(r) = m {
                assert!(r.errors.is_empty(), "{:?}", r.errors);
            }
        }
    }

    #[test]
    fn detects_and_classifies() {
        let root = sandbox("detect");
        let v = scan_dir(&root);
        let port = v.iter().find(|i| i.root.ends_with("fakeport")).expect("port found");
        let game = v.iter().find(|i| i.root.ends_with("game")).expect("game found");
        assert_eq!(game.kind, Kind::GameData);
        assert_eq!(port.size_of(Cat::Save), 50);
        assert_eq!(port.size_of(Cat::Cache), 2020);
        assert_eq!(game.size_of(Cat::Protected), 500, "ttdb protected");
        assert_eq!(game.size_of(Cat::Cache), 300);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cache_only_keeps_saves_settings_program() {
        let root = sandbox("cache");
        clean(&root, Mode::CacheOnly);
        let p = root.join("fakeport");
        assert!(!p.join("cache").exists() && !p.join("logs").exists());
        assert!(p.join("data/7952987A/saves/0009000000000001/slot1").exists());
        assert!(p.join("data/7952987A/settings.ini").exists() && p.join("settings.ini").exists());
        assert!(p.join("victory.exe").exists());
        let g = root.join("game");
        assert!(!g.join("data/7952987A/temp").exists());
        assert!(g.join("data/7952987A/saves/a").exists() && g.join("common.rpf").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn keep_saves_removes_rest() {
        let root = sandbox("saves");
        clean(&root, Mode::KeepSaves);
        let p = root.join("fakeport");
        assert!(p.join("data/7952987A/saves/0009000000000001/slot1").exists());
        assert!(!p.join("victory.exe").exists() && !p.join("settings.ini").exists() && !p.join("bin").exists());
        assert!(!p.join("cache").exists());
        let g = root.join("game");
        assert!(g.join("data/7952987A/saves/a").exists());
        assert!(g.join("game_scarlett_master.exe").exists() && g.join("data/ttdb/graphics/x.ttpf").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_all_never_touches_game_files() {
        let root = sandbox("all");
        clean(&root, Mode::All);
        assert!(!root.join("fakeport").exists());
        let g = root.join("game");
        assert!(!g.join("data/7952987A").exists());
        assert!(g.join("game_scarlett_master.exe").exists());
        assert!(g.join("common.rpf").exists());
        assert!(g.join("data/ttdb/graphics/x.ttpf").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn timestamp_format() {
        assert_eq!(timestamp().len(), 19);
    }
}
