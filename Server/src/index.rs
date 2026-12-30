use serde::{Deserialize, Serialize};
mod changes;
mod progress;
mod scan;
use super::*;
use changes::Journal;
pub use changes::watch;
pub use progress::{Meter, Status};
use rusqlite::params;
use scan::Patch;
use std::{os::unix::fs::MetadataExt, time::Instant};

// A freshness check on the first page of a client request, never a timer.
// No worker opens SQLite or inspects the tree while the library is idle.
const MAX_AUDIT_AGE: Duration = Duration::from_secs(15 * 60);

pub struct Library {
    pub name: String,
    path: PathBuf,
    pub root: File,
    pub data: PathBuf,
    pub publish: Mutex<()>,
    changes: Mutex<Journal>,
    // Independent cursors allow two workspaces to page through different folders.
    scans: Mutex<BTreeMap<String, Snapshot>>,
}
struct Snapshot {
    serial: u64,
    identity: (u64, u64),
    needs_audit: bool,
    last_audit: Instant,
    revision: String,
}
impl Library {
    pub fn new(name: &str, path: PathBuf, data: PathBuf) -> Result<Self> {
        fs::create_dir_all(&data)?;
        let root = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(&path)?;
        let db = open_db(&data.join("index.sqlite3"))?;
        db.execute_batch("PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS files(
                path TEXT PRIMARY KEY,stamp TEXT NOT NULL,hash TEXT NOT NULL,size INTEGER NOT NULL,mtime INTEGER NOT NULL
            ) WITHOUT ROWID;")?;
        Ok(Self {
            name: name.into(),
            path,
            root,
            data,
            publish: Mutex::new(()),
            changes: Mutex::default(),
            scans: Mutex::new(BTreeMap::new()),
        })
    }
    pub fn folders(&self) -> Result<Vec<String>> {
        let mut names = vec![];
        storage::entries(&self.root, |path, _, dir| {
            if dir {
                names.push(path.to_owned())
            }
            Ok(())
        })?;
        names.sort();
        Ok(names)
    }
    #[cfg(test)]
    pub fn page(&self, cursor: Cursor) -> Result<Page> {
        self.page_metered(cursor, &Meter::default())
    }
    pub fn page_metered(&self, cursor: Cursor, meter: &Meter) -> Result<Page> {
        let mut scans = self
            .scans
            .lock()
            .map_err(|_| anyhow::anyhow!("index lock"))?;
        meter.check()?;
        let mut db = open_db(&self.data.join("index.sqlite3"))?;
        let scope = Scope::new(&cursor.folder);
        match (&cursor.revision, &cursor.after) {
            (None, None) => {
                let folder = &cursor.folder;
                self.refresh(&mut db, &mut scans, folder, cursor.full, meter)?;
                // A notification racing the walk cannot disappear into a fresh
                // snapshot. Catch up once. Do not issue a plan for a moving target.
                if self.journal().newer(folder, scans[folder].serial) {
                    let prior = meter.get();
                    self.refresh(&mut db, &mut scans, folder, false, meter)?;
                    ensure!(
                        !self.journal().newer(folder, scans[folder].serial),
                        "directory still changing"
                    );
                    meter.update(|s| {
                        if prior.mode == "full" || prior.mode == "audit" {
                            s.mode = prior.mode;
                        }
                        s.checked += prior.checked;
                        s.dirs += prior.dirs;
                        s.reused += prior.reused;
                        s.done += prior.done;
                        s.total += prior.total;
                        s.bytes = s.bytes.saturating_add(prior.bytes);
                        s.size = s.size.saturating_add(prior.size);
                    });
                }
            }
            (Some(r), Some(after)) => {
                let identity = self.live_root(&cursor.folder)?.1;
                ensure!(
                    !cursor.full
                        && scans
                            .get(&cursor.folder)
                            .is_some_and(|s| *r == s.revision && s.identity == identity)
                        && after.starts_with(&scope.prefix)
                        && storage::valid(after),
                    "snapshot expired"
                );
                meter.update(|s| {
                    s.phase = "ready";
                    s.mode = "page";
                });
            }
            _ => anyhow::bail!("incomplete cursor"),
        }
        let snapshot = scans
            .get(&cursor.folder)
            .context("missing index snapshot")?;
        let mut stmt = db.prepare(
            "SELECT path,hash,size,mtime FROM files
             WHERE path > ?1 AND path < COALESCE(?2, x'FF') ORDER BY path LIMIT 513",
        )?;
        let after = cursor.after.as_deref().unwrap_or(&scope.prefix);
        let mut rows = stmt.query(params![after, scope.end])?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let hash: String = row.get(1)?;
            entries.push(Entry {
                path: row.get(0)?,
                file: Item {
                    dir: hash == "folder",
                    hash,
                    size: row.get(2)?,
                    time: row.get(3)?,
                },
            });
        }
        let more = entries.len() > 512;
        entries.truncate(512);
        Ok(Page {
            revision: snapshot.revision.clone(),
            folder: cursor.folder,
            entries,
            more,
        })
    }
}

#[derive(Deserialize, Default)]
pub struct Cursor {
    pub full: bool,
    pub folder: String,
    pub revision: Option<String>,
    pub after: Option<String>,
}
#[derive(Serialize)]
pub struct Page {
    pub revision: String,
    pub folder: String,
    pub entries: Vec<Entry>,
    pub more: bool,
}
#[derive(Serialize)]
pub struct Entry {
    pub path: String,
    pub file: Item,
}
#[derive(Serialize)]
pub struct Item {
    pub hash: String,
    pub size: u64,
    pub time: i64,
    pub dir: bool,
}

// With SQLite BINARY collation, '/' is immediately followed by '0'. The
// open interval excludes the folder itself, lookalike siblings and SQL
// wildcard surprises. For the whole library a BLOB sorts after all TEXT.
struct Scope {
    prefix: String,
    end: Option<String>,
}
impl Scope {
    fn new(folder: &str) -> Self {
        if folder.is_empty() {
            Self {
                prefix: String::new(),
                end: None,
            }
        } else {
            Self {
                prefix: format!("{folder}/"),
                end: Some(format!("{folder}0")),
            }
        }
    }
}

impl Library {
    fn live_root(&self, folder: &str) -> Result<(File, (u64, u64))> {
        let current = self.path.symlink_metadata()?;
        let pinned = self.root.metadata()?;
        ensure!(
            current.is_dir() && (current.dev(), current.ino()) == (pinned.dev(), pinned.ino()),
            "library root changed"
        );
        let f = if folder.is_empty() {
            self.root.try_clone()?
        } else {
            storage::project(&self.root, folder)?
        };
        let m = f.metadata()?;
        Ok((f, (m.dev(), m.ino())))
    }

    // Serialize SQLite publication and paging, but never hold the change log
    // across filesystem I/O. Events arriving mid-scan survive the commit.
    fn refresh(
        &self,
        db: &mut Connection,
        scans: &mut BTreeMap<String, Snapshot>,
        folder: &str,
        full: bool,
        meter: &Meter,
    ) -> Result<()> {
        let (root, identity) = self.live_root(folder)?;
        let prev = scans.get(folder);
        let (seq, patch) = {
            let journal = self.journal();
            let patch = prev
                .filter(|s| !full && !s.needs_audit && s.identity == identity)
                .and_then(|s| journal.patch(folder, s));
            (journal.serial, patch)
        };
        let last_audit = prev.map(|s| s.last_audit);

        let changed = if patch.as_ref().is_some_and(Patch::is_empty) {
            meter.update(|s| {
                *s = Status {
                    mode: "cached",
                    ..Default::default()
                }
            });
            false
        } else {
            scan::reconcile(db, &root, &Scope::new(folder), full, patch.as_ref(), meter)?
        };
        if changed {
            for (other, s) in scans.iter_mut() {
                if folder.is_empty() || other.is_empty() || other == folder {
                    s.revision = secret(16);
                }
            }
        }
        // Scoped walks omit their parent. A previously unseen top-level
        // directory must be reconciled before the whole library can reuse it.
        if !folder.is_empty()
            && let Some(whole) = scans.get_mut("")
            && !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM files WHERE path=? AND hash='folder')",
                [folder],
                |row| row.get::<_, bool>(0),
            )?
        {
            whole.needs_audit = true;
            whole.revision = secret(16);
        }
        // A replacement during a long read cannot authorize an old page.
        ensure!(self.live_root(folder)?.1 == identity, "index root replaced");
        let revision = scans
            .get(folder)
            .map(|s| s.revision.clone())
            .unwrap_or_else(|| secret(16));
        scans.insert(
            folder.to_owned(),
            Snapshot {
                serial: seq,
                identity,
                needs_audit: false,
                revision,
                // Cache hits and patches must not postpone a future audit.
                last_audit: if patch.is_some() {
                    last_audit.unwrap_or_else(Instant::now)
                } else {
                    Instant::now()
                },
            },
        );
        self.journal().prune(scans);
        meter.update(|s| {
            s.phase = "ready";
            s.path.clear()
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
