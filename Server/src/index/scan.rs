use super::*;
use rusqlite::{OptionalExtension, Transaction, params};
use std::collections::BTreeSet;

// None means audit every descendant. A patch contains only paths touched by
// notifications, relative to the requested folder. Whole subtrees cover any
// nested notifications, including both halves of directory moves.
#[derive(Default)]
pub(super) struct Patch {
    whole: bool,
    children: BTreeMap<String, Patch>,
}
impl Patch {
    pub(super) fn add(&mut self, path: &str) {
        let mut here = self;
        for name in path.split('/') {
            if here.whole {
                return;
            }
            here = here.children.entry(name.to_owned()).or_default();
        }
        here.whole = true;
        here.children.clear();
    }
    pub(super) fn is_empty(&self) -> bool {
        !self.whole && self.children.is_empty()
    }
}

struct Pending {
    path: String,
    raw: String,
    stamp: String,
    size: u64,
    mtime: i64,
}
struct Scan<'a, 'db> {
    tx: &'a Transaction<'db>,
    meter: &'a Meter,
    full: bool,
    changed: bool,
    pending: Vec<Pending>,
}

pub(super) fn reconcile(
    db: &mut Connection,
    root: &File,
    scope: &Scope,
    full: bool,
    patch: Option<&Patch>,
    meter: &Meter,
) -> Result<bool> {
    let tx = db.transaction()?;
    tx.execute_batch("CREATE TEMP TABLE seen(path TEXT PRIMARY KEY) WITHOUT ROWID;")?;
    let previous = if patch.is_none() {
        tx.query_row("SELECT count(*) FROM files WHERE hash!='folder' AND path > ?1 AND path < COALESCE(?2,x'FF')",params![scope.prefix,scope.end],|r|r.get(0))?
    } else {
        0
    };
    meter.update(|s| {
        *s = Status {
            phase: "discover",
            mode: if full {
                "full"
            } else if patch.is_some() {
                "delta"
            } else {
                "audit"
            },
            previous,
            ..Default::default()
        }
    });
    let mut scan = Scan {
        tx: &tx,
        meter,
        full,
        changed: false,
        pending: Vec::new(),
    };
    scan.walk(root, &scope.prefix, "", patch)?;
    if patch.is_none() {
        scan.prune(scope)?;
    }
    scan.hash_pending(root)?;
    meter.update(|s| {
        s.phase = "commit";
        s.path.clear()
    });
    let changed = scan.changed;
    drop(scan);
    tx.execute_batch("DROP TABLE seen;")?;
    meter.check()?;
    tx.commit()?;
    Ok(changed)
}

impl Scan<'_, '_> {
    fn prune(&mut self, scope: &Scope) -> Result<()> {
        self.changed |= self.tx.execute("DELETE FROM files WHERE path > ?1 AND path < COALESCE(?2,x'FF') AND path NOT IN (SELECT path FROM seen)",params![scope.prefix,scope.end])?!=0;
        Ok(())
    }
    fn drop_tree(&mut self, path: &str, include_self: bool) -> Result<()> {
        let scope = Scope::new(path);
        if include_self {
            self.changed |= self
                .tx
                .prepare_cached("DELETE FROM files WHERE path=?")?
                .execute([path])?
                != 0;
        }
        self.changed |= self
            .tx
            .prepare_cached("DELETE FROM files WHERE path > ?1 AND path < ?2")?
            .execute(params![scope.prefix, scope.end])?
            != 0;
        Ok(())
    }
    fn store(&mut self, path: &str, stamp: &str, hash: &str, size: u64, mtime: i64) -> Result<()> {
        self.changed |= self.tx.prepare_cached("INSERT INTO files VALUES(?,?,?,?,?) ON CONFLICT(path) DO UPDATE SET stamp=excluded.stamp,hash=excluded.hash,size=excluded.size,mtime=excluded.mtime WHERE files.stamp!=excluded.stamp OR files.hash!=excluded.hash")?
            .execute(params![path,stamp,hash,size,mtime])?!=0;
        Ok(())
    }
    fn walk(
        &mut self,
        parent: &File,
        prefix: &str,
        raw_prefix: &str,
        patch: Option<&Patch>,
    ) -> Result<()> {
        self.meter.check()?;
        let mut missing: BTreeSet<&str> = patch
            .into_iter()
            .flat_map(|p| p.children.keys().map(String::as_str))
            .collect();
        storage::selected_entries(
            parent,
            |name| patch.is_none_or(|p| p.children.contains_key(name)),
            |name, raw, dir| {
                self.meter.check()?;
                missing.remove(name);
                let path = format!("{prefix}{name}");
                let raw_path = format!("{raw_prefix}{raw}");
                ensure!(storage::valid(&path), "invalid index path");
                self.tx
                    .prepare_cached("INSERT INTO seen VALUES(?)")?
                    .execute([&path])?;
                let file = storage::child(parent, raw, dir)?;
                let old: Option<String> = self
                    .tx
                    .prepare_cached("SELECT stamp FROM files WHERE path=?")?
                    .query_row([&path], |r| r.get(0))
                    .optional()?;
                if dir {
                    self.meter.update(|s| {
                        s.dirs += 1;
                        s.path.clone_from(&path);
                    });
                    let existing = old.as_deref() == Some("dir");
                    if !existing {
                        self.store(&path, "dir", "folder", 0, 0)?;
                    }
                    let next = patch
                        .and_then(|p| p.children.get(name))
                        .filter(|n| !n.whole && existing);
                    self.walk(&file, &format!("{path}/"), &format!("{raw_path}/"), next)?;
                    if patch.is_some() && next.is_none() {
                        self.prune(&Scope::new(&path))?;
                    }
                } else {
                    if patch.is_some() && old.as_deref() == Some("dir") {
                        self.drop_tree(&path, false)?;
                    }
                    let meta = file.metadata()?;
                    let stamp = storage::stamp(&meta);
                    let hit = !self.full && old.as_ref() == Some(&stamp);
                    self.meter.update(|s| {
                        s.checked += 1;
                        s.path.clone_from(&path);
                        if hit {
                            s.reused += 1
                        } else {
                            s.size = s.size.saturating_add(meta.len());
                            s.total += 1
                        }
                    });
                    if !hit {
                        self.pending.push(Pending {
                            path,
                            raw: raw_path,
                            stamp,
                            size: meta.len(),
                            mtime: meta
                                .mtime()
                                .saturating_mul(1_000_000_000)
                                .saturating_add(meta.mtime_nsec()),
                        });
                    }
                }
                Ok(())
            },
        )?;
        for name in missing {
            self.meter.check()?;
            self.drop_tree(&format!("{prefix}{name}"), true)?;
        }
        Ok(())
    }

    fn hash_pending(&mut self, root: &File) -> Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        self.meter.update(|s| s.phase = "hash");
        for entry in std::mem::take(&mut self.pending) {
            self.meter.check()?;
            self.meter.update(|s| s.path.clone_from(&entry.path));
            // Resolve the raw on-disk spelling beneath the pinned scope again,
            // without following symlinks or keeping thousands of fds open.
            let mut parent = root.try_clone()?;
            let mut parts = entry.raw.split('/').peekable();
            let mut file = loop {
                let part = parts.next().context("empty index path")?;
                if parts.peek().is_none() {
                    break storage::child(&parent, part, false)?;
                }
                parent = storage::child(&parent, part, true)?;
            };
            ensure!(
                storage::stamp(&file.metadata()?) == entry.stamp,
                "file changed before hashing"
            );
            let hash = storage::sha_with_progress(&mut file, None, |n| {
                self.meter.check()?;
                self.meter.update(|s| s.bytes = s.bytes.saturating_add(n));
                Ok(())
            })?;
            ensure!(
                storage::stamp(&file.metadata()?) == entry.stamp,
                "file changed during scan"
            );
            self.store(&entry.path, &entry.stamp, &hash, entry.size, entry.mtime)?;
            self.meter.update(|s| s.done += 1);
        }
        Ok(())
    }
}
