use super::*;
use notify::{
    EventKind, RecommendedWatcher, RecursiveMode, Watcher,
    event::{AccessKind, AccessMode},
};
use unicode_normalization::UnicodeNormalization;

const LIMIT_PATHS: usize = 4096;

// Notifications only update bounded in-memory state. Resolve the paths
// against the live directory on the next comparison, never in the callback.
// Each snapshot acknowledges only the events it actually observed. In
// particular a scoped scan must not consume the whole library's cursor.
#[derive(Default)]
pub(super) struct Journal {
    pub(super) watching: bool,
    pub(super) serial: u64,
    pub(super) reset: u64,
    paths: BTreeMap<String, u64>,
}
impl Journal {
    fn invalidate(&mut self) {
        self.serial += 1;
        self.reset = self.serial;
        self.paths.clear();
    }
    fn record(&mut self, path: &str) {
        if !self.watching {
            return;
        }
        if !storage::valid(path) {
            self.invalidate();
            return;
        }
        self.serial += 1;
        self.paths.insert(path.to_owned(), self.serial);
        if self.paths.len() > LIMIT_PATHS {
            self.invalidate();
        }
    }
    pub(super) fn newer(&self, folder: &str, serial: u64) -> bool {
        self.serial > serial
            && (self.reset > serial
                || self.paths.iter().any(|(path, seq)| {
                    *seq > serial && (folder.is_empty() || path.split('/').next() == Some(folder))
                }))
    }

    pub(super) fn patch(&self, folder: &str, snapshot: &Snapshot) -> Option<Patch> {
        if !self.watching
            || self.reset > snapshot.serial
            || snapshot.last_audit.elapsed() >= MAX_AUDIT_AGE
        {
            return None;
        }
        let mut patch = Patch::default();
        if snapshot.serial != self.serial {
            for (path, seq) in &self.paths {
                if *seq <= snapshot.serial {
                    continue;
                }
                if path == folder {
                    return None;
                }
                if folder.is_empty() {
                    patch.add(path)
                } else if let Some(child) =
                    path.strip_prefix(folder).and_then(|s| s.strip_prefix('/'))
                {
                    patch.add(child)
                }
            }
        }
        Some(patch)
    }
    pub(super) fn prune(&mut self, scans: &BTreeMap<String, Snapshot>) {
        self.paths.retain(|path, seq| {
            let pending = |scope: &str| scans.get(scope).is_some_and(|s| s.serial < *seq);
            pending("") || pending(path.split('/').next().unwrap_or_default())
        });
    }
}

impl Library {
    pub(super) fn journal(&self) -> std::sync::MutexGuard<'_, Journal> {
        self.changes.lock().unwrap_or_else(|p| p.into_inner())
    }
    pub fn invalidate(&self) {
        self.journal().invalidate();
    }
    pub fn note_path(&self, path: &str) {
        self.journal().record(path);
    }
    pub(super) fn notify(&self, evt: notify::Result<notify::Event>) {
        let Ok(e) = evt else {
            let mut log = self.journal();
            log.watching = false;
            log.invalidate();
            eprintln!("{} · watcher error, metadata checks enabled", self.name);
            return;
        };
        if e.need_rescan() {
            // Dropped directory creation events can also mean missing watches.
            let mut log = self.journal();
            log.watching = false;
            log.invalidate();
            eprintln!("{} · file event loss, metadata checks enabled", self.name);
            return;
        }
        if matches!(e.kind, EventKind::Access(_))
            && !matches!(
                e.kind,
                EventKind::Access(AccessKind::Close(AccessMode::Write))
            )
        {
            return;
        }
        if e.paths.is_empty() || matches!(e.kind, EventKind::Other | EventKind::Any) {
            self.invalidate();
            return;
        }
        let mut log = self.journal();
        for path in &e.paths {
            let Some(raw) = path.strip_prefix(&self.path).ok().and_then(Path::to_str) else {
                log.invalidate();
                return;
            };
            if raw.is_empty() {
                log.invalidate();
                continue;
            }
            // Internal temporary files and excluded paths never enter the index.
            if raw.split('/').any(|part| !storage::valid(part)) {
                continue;
            }
            log.record(&raw.nfc().collect::<String>());
        }
    }
}

pub fn watch(server: &Server) -> Vec<RecommendedWatcher> {
    let mut watchers = Vec::new();
    for book in server.books.values() {
        let target = Arc::clone(book);
        let watcher = RecommendedWatcher::new(
            move |evt| target.notify(evt),
            notify::Config::default().with_follow_symlinks(false),
        );
        book.journal().watching = true;
        if let Ok(mut w) = watcher
            && w.watch(&book.path, RecursiveMode::Recursive).is_ok()
        {
            watchers.push(w);
        } else {
            book.journal().watching = false;
            book.invalidate();
            eprintln!(
                "{} · file notifications unavailable, using metadata scans",
                book.name
            );
        }
    }
    watchers
}
