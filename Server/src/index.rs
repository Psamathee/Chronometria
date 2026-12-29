use super::*;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::{
    os::unix::fs::MetadataExt,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Instant,
};

pub struct Library {
    pub name: String,
    path: PathBuf,
    pub root: File,
    pub data: PathBuf,
    pub publish: Mutex<()>,
    epoch: AtomicU64,
    watching: AtomicBool,
    // Independent cursors allow two workspaces to page through different folders.
    scans: Mutex<BTreeMap<String, Snapshot>>,
}
struct Snapshot {
    epoch: u64,
    checked: Instant,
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
            epoch: AtomicU64::new(1),
            watching: AtomicBool::new(false),
            scans: Mutex::new(BTreeMap::new()),
        })
    }
    pub fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::Release);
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
    pub fn page(&self, cursor: Cursor) -> Result<Page> {
        let mut scans = self
            .scans
            .lock()
            .map_err(|_| anyhow::anyhow!("index lock"))?;
        let mut db = open_db(&self.data.join("index.sqlite3"))?;
        let epoch = self.epoch.load(Ordering::Acquire);
        let scope = Scope::new(&cursor.folder);
        match (&cursor.revision, &cursor.after) {
            (None, None) => {
                let root = if cursor.folder.is_empty() {
                    self.root.try_clone()?
                } else {
                    storage::project(&self.root, &cursor.folder)?
                };
                let fresh = scans.get(&cursor.folder).is_some_and(|snapshot| {
                    self.watching.load(Ordering::Relaxed)
                        && snapshot.epoch == epoch
                        && snapshot.checked.elapsed() < Duration::from_secs(30)
                });
                if cursor.full || !fresh {
                    let changed = reconcile(&mut db, &root, &scope, cursor.full)?;
                    // A whole-library update can alter any folder's pages. A
                    // scoped update can only affect that folder and the whole.
                    if changed {
                        if cursor.folder.is_empty() {
                            scans.clear();
                        } else {
                            scans.remove("");
                            scans.remove(&cursor.folder);
                        }
                    }
                    let snapshot = scans
                        .entry(cursor.folder.clone())
                        .or_insert_with(|| Snapshot {
                            epoch,
                            checked: Instant::now(),
                            revision: secret(16),
                        });
                    snapshot.checked = Instant::now();
                    snapshot.epoch = epoch;
                }
            }
            (Some(r), Some(after)) => {
                ensure!(
                    !cursor.full
                        && scans.get(&cursor.folder).is_some_and(|s| *r == s.revision)
                        && after.starts_with(&scope.prefix)
                        && storage::valid(after),
                    "snapshot expired"
                );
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
            can_remove: true,
            revision: snapshot.revision.clone(),
            folder: cursor.folder,
            entries,
            more,
        })
    }
}

#[derive(Deserialize, Default)]
pub struct Cursor {
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub folder: String,
    pub revision: Option<String>,
    pub after: Option<String>,
}
#[derive(Serialize)]
pub struct Page {
    pub can_remove: bool,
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

fn reconcile(db: &mut Connection, root: &File, scope: &Scope, full: bool) -> Result<bool> {
    let tx = db.transaction()?;
    tx.execute_batch("CREATE TEMP TABLE seen(path TEXT PRIMARY KEY) WITHOUT ROWID;")?;
    let mut changed = false;
    walk(&tx, root, &scope.prefix, full, &mut changed)?;
    changed |= tx.execute(
        "DELETE FROM files WHERE path > ?1 AND path < COALESCE(?2, x'FF')
         AND path NOT IN (SELECT path FROM seen)",
        params![scope.prefix, scope.end],
    )? != 0;
    tx.execute_batch("DROP TABLE seen;")?;
    tx.commit()?;
    Ok(changed)
}
fn walk(
    tx: &Transaction<'_>,
    parent: &File,
    prefix: &str,
    full: bool,
    changed: &mut bool,
) -> Result<()> {
    storage::entries(parent, |name, raw, is_dir| {
        let path = format!("{prefix}{name}");
        ensure!(storage::valid(&path), "unsupported path");
        tx.prepare_cached("INSERT INTO seen VALUES(?)")?
            .execute([&path])?;
        let mut f = storage::child(parent, raw, is_dir)?;
        let meta = f.metadata()?;
        let stamp = if is_dir {
            "dir".to_string()
        } else {
            storage::stamp(&meta)
        };
        let old: Option<String> = tx
            .prepare_cached("SELECT stamp FROM files WHERE path=?")?
            .query_row([&path], |r| r.get(0))
            .optional()?;
        if full || old.as_ref() != Some(&stamp) {
            let (hash, size, mtime) = if is_dir {
                ("folder".to_string(), 0u64, 0i64)
            } else {
                let hash = storage::sha(&mut f, None)?;
                ensure!(
                    storage::stamp(&f.metadata()?) == stamp,
                    "file changed during scan"
                );
                (
                    hash,
                    meta.len(),
                    meta.mtime()
                        .saturating_mul(1_000_000_000)
                        .saturating_add(meta.mtime_nsec()),
                )
            };
            *changed |= tx.prepare_cached("INSERT INTO files VALUES(?,?,?,?,?)
                ON CONFLICT(path) DO UPDATE SET stamp=excluded.stamp,hash=excluded.hash,size=excluded.size,mtime=excluded.mtime
                WHERE files.stamp!=excluded.stamp OR files.hash!=excluded.hash")?
                .execute(params![path,stamp,hash,size,mtime])?!=0;
        }
        if is_dir {
            walk(tx, &f, &format!("{path}/"), full, changed)?;
        }
        Ok(())
    })
}

// Events are hints. On overflow/error or unsupported mounts, recheck metadata on each comparison.
pub fn watch(server: &Server) -> Vec<RecommendedWatcher> {
    let mut watchers = vec![];
    for book in server.books.values() {
        let target = Arc::clone(book);
        let watcher = RecommendedWatcher::new(
            move |evt: notify::Result<notify::Event>| {
                match evt {
                    Ok(e) if matches!(e.kind, EventKind::Access(_)) => return,
                    Err(_) => target.watching.store(false, Ordering::Relaxed),
                    _ => {}
                }
                target.invalidate();
            },
            notify::Config::default().with_follow_symlinks(false),
        );
        if let Ok(mut w) = watcher
            && w.watch(&book.path, RecursiveMode::Recursive).is_ok()
        {
            book.watching.store(true, Ordering::Relaxed);
            watchers.push(w);
            continue;
        }
        eprintln!(
            "{} · file notifications unavailable, using metadata scans",
            book.name
        );
    }
    watchers
}
