use crate::win::{Hwnd, PostMessageW, WM_BATCH};

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const POLL: Duration = Duration::from_millis(400);
const STABLE: Duration = Duration::from_millis(150);
const BATCH: Duration = Duration::from_millis(1500);
const CLEANUP_INTERVAL: Duration = Duration::from_secs(6 * 3600);
const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: SystemTime,
}

type Snapshot = HashMap<PathBuf, Stamp>;

pub struct Watcher {
    folder: PathBuf,
    known: Snapshot,
}

fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "heic" | "heif"
            )
        })
}

fn stamp(path: &Path) -> Option<Stamp> {
    let metadata = fs::metadata(path).ok()?;

    if !metadata.is_file() {
        return None;
    }

    Some(Stamp {
        size: metadata.len(),
        modified: metadata.modified().ok()?,
    })
}

fn scan(folder: &Path) -> Option<Snapshot> {
    let mut files = HashMap::new();

    for entry in fs::read_dir(folder).ok()?.flatten() {
        let path = entry.path();

        if supported(&path) {
            if let Some(s) = stamp(&path) {
                files.insert(path, s);
            }
        }
    }

    Some(files)
}

fn readable(path: &Path) -> bool {
    let mut byte = [0u8];

    File::open(path)
        .and_then(|mut file| file.read_exact(&mut byte))
        .is_ok()
}

fn cleanup_expired(folder: &Path) {
    let now = SystemTime::now();
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !supported(&path) {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if let Ok(modified) = meta.modified() {
            if now.duration_since(modified).is_ok_and(|age| age > MAX_AGE) {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

pub fn latest_in_folders(folders: &[&Path]) -> Vec<PathBuf> {
    let mut best: Option<(PathBuf, SystemTime)> = None;
    for folder in folders {
        let Some(snapshot) = scan(folder) else {
            continue;
        };
        for (path, s) in snapshot {
            if s.size == 0 {
                continue;
            }
            if best.as_ref().is_none_or(|(_, m)| s.modified > *m) {
                best = Some((path, s.modified));
            }
        }
    }
    best.map(|(p, _)| vec![p]).unwrap_or_default()
}

impl Watcher {
    pub fn new(folder: PathBuf) -> Self {
        let known = scan(&folder).unwrap_or_default();

        Self { folder, known }
    }

    pub fn latest(&self) -> Vec<PathBuf> {
        self.known
            .iter()
            .filter(|(_, s)| s.size > 0)
            .max_by_key(|(_, s)| s.modified)
            .map(|(path, _)| vec![path.clone()])
            .unwrap_or_default()
    }

    pub fn start(
        self,
        hwnd: Hwnd,
        tx: Sender<Vec<PathBuf>>,
        stop: Arc<AtomicBool>,
        auto_cleanup: Arc<AtomicBool>,
    ) {
        thread::spawn(move || {
            if auto_cleanup.load(Ordering::Relaxed) {
                cleanup_expired(&self.folder);
            }
            let mut known = scan(&self.folder).unwrap_or(self.known);
            let mut pending = HashMap::<PathBuf, (Stamp, Instant)>::new();
            let mut batch = HashMap::<PathBuf, Stamp>::new();
            let mut last_ready: Option<Instant> = None;
            let mut next_scan = Instant::now() + POLL;
            let mut next_cleanup = Instant::now() + CLEANUP_INTERVAL;

            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let now = Instant::now();

                if now >= next_cleanup {
                    next_cleanup = now + CLEANUP_INTERVAL;
                    if auto_cleanup.load(Ordering::Relaxed) {
                        cleanup_expired(&self.folder);
                    }
                }

                if now >= next_scan {
                    next_scan = now + POLL;

                    if let Some(current) = scan(&self.folder) {
                        known.retain(|p, _| current.contains_key(p));
                        pending.retain(|p, _| current.contains_key(p));
                        batch.retain(|p, _| current.contains_key(p));

                        for (path, s) in current {
                            if known.get(&path) != Some(&s) {
                                known.insert(path.clone(), s);
                                batch.remove(&path);
                                pending.insert(path, (s, now));
                            }
                        }
                    }
                }

                let due: Vec<_> = pending
                    .iter()
                    .filter(|(_, (_, t))| now.duration_since(*t) >= STABLE)
                    .map(|(p, (s, _))| (p.clone(), *s))
                    .collect();

                for (path, old) in due {
                    match stamp(&path) {
                        Some(s) if s != old => {
                            known.insert(path.clone(), s);
                            pending.insert(path, (s, now));
                        }

                        Some(s) if s.size > 0 && readable(&path) => {
                            pending.remove(&path);

                            if batch.is_empty() {
                                last_ready = Some(now);
                            }

                            batch.insert(path, s);
                        }

                        _ => {
                            pending.insert(path, (old, now));
                        }
                    }
                }

                if last_ready.is_some_and(|t| now.duration_since(t) >= BATCH) {
                    let mut files: Vec<_> = batch.drain().collect();

                    files.sort_by(|a, b| {
                        b.1.modified
                            .cmp(&a.1.modified)
                            .then_with(|| b.0.cmp(&a.0))
                    });

                    let paths: Vec<_> =
                        files.into_iter().map(|(p, _)| p).collect();

                    if !paths.is_empty() {
                        if tx.send(paths).is_err() {
                            break;
                        }

                        unsafe {
                            if PostMessageW(hwnd, WM_BATCH, 0, 0) == 0 {
                                break;
                            }
                        }
                    }

                    last_ready = None;
                }

                thread::sleep(Duration::from_millis(25));
            }
        });
    }
}