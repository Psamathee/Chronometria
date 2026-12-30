use super::*;
use notify::{
    Event, EventKind,
    event::{Flag, ModifyKind, RenameMode},
};
use std::os::unix::fs::symlink;
use tempfile::TempDir;

fn fixture() -> Result<(TempDir, Library)> {
    let home = tempfile::tempdir()?;
    let root = home.path().join("root");
    fs::create_dir_all(root.join("音乐/一"))?;
    fs::create_dir_all(root.join("音乐/二"))?;
    fs::create_dir_all(root.join("文字"))?;
    fs::write(root.join("音乐/一/a"), "one")?;
    fs::write(root.join("音乐/二/b"), "two")?;
    fs::write(root.join("文字/文稿"), "doc")?;
    let lib = Library::new("test", root, home.path().join("index"))?;
    lib.journal().watching = true;
    Ok((home, lib))
}
fn scan(lib: &Library, name: &str, full: bool) -> Result<(Page, Status)> {
    let meter = Meter::default();
    let page = lib.page_metered(
        Cursor {
            folder: name.to_owned(),
            full,
            ..Default::default()
        },
        &meter,
    )?;
    Ok((page, meter.get()))
}
fn hash(page: &Page, name: &str) -> Option<String> {
    page.entries
        .iter()
        .find(|v| v.path == name)
        .map(|v| v.file.hash.clone())
}

#[test]
fn incremental_reuses_unchanged_and_updates_only_one_file() -> Result<()> {
    let (_tmp, lib) = fixture()?;
    let (_, first) = scan(&lib, "音乐", false)?;
    assert_eq!(
        (first.mode, first.checked, first.done, first.bytes),
        ("audit", 2, 2, 6)
    );
    lib.scans
        .lock()
        .unwrap()
        .get_mut("音乐")
        .unwrap()
        .last_audit -= Duration::from_secs(120);
    let (_, cached) = scan(&lib, "音乐", false)?;
    assert_eq!(
        (cached.mode, cached.checked, cached.bytes),
        ("cached", 0, 0)
    );
    let file = lib.path.join("音乐/一/a");
    let time = file.metadata()?.modified()?;
    fs::write(&file, "new")?;
    File::open(&file)?.set_modified(time)?;
    for _ in 0..4 {
        lib.note_path("音乐/一/a");
    }
    let (updated, delta) = scan(&lib, "音乐", false)?;
    assert_eq!(hash(&updated, "音乐/一/a"), Some(digest("new")));
    assert_eq!(
        (
            delta.mode,
            delta.checked,
            delta.dirs,
            delta.done,
            delta.bytes
        ),
        ("delta", 1, 1, 1, 3)
    );
    let (_, forced) = scan(&lib, "音乐", true)?;
    assert_eq!(
        (
            forced.mode,
            forced.previous,
            forced.reused,
            forced.done,
            forced.bytes
        ),
        ("full", 2, 0, 2, 6)
    );
    Ok(())
}

#[test]
fn renamed_directory_replaced_by_file_and_link() -> Result<()> {
    let (tmp, lib) = fixture()?;
    scan(&lib, "音乐", false)?;
    let prev = lib.path.join("音乐/一");
    let next = lib.path.join("音乐/一_%");
    fs::rename(&prev, &next)?;
    lib.notify(Ok(Event::new(EventKind::Modify(ModifyKind::Name(
        RenameMode::Both,
    )))
    .add_path(prev)
    .add_path(next.clone())));
    let (page, delta) = scan(&lib, "音乐", false)?;
    assert_eq!(delta.checked, 1);
    assert_eq!(hash(&page, "音乐/一/a"), None);
    assert_eq!(hash(&page, "音乐/一_%/a"), Some(digest("one")));
    fs::remove_dir_all(&next)?;
    fs::write(&next, "file")?;
    lib.note_path("音乐/一_%");
    let (page, _) = scan(&lib, "音乐", false)?;
    assert_eq!(hash(&page, "音乐/一_%/a"), None);
    assert_eq!(hash(&page, "音乐/一_%"), Some(digest("file")));
    fs::remove_file(&next)?;
    symlink(tmp.path().join("index"), &next)?;
    lib.note_path("音乐/一_%");
    let (page, _) = scan(&lib, "音乐", false)?;
    assert_eq!(page.entries.len(), 2);
    assert_eq!(hash(&page, "音乐/二/b"), Some(digest("two")));
    Ok(())
}

#[test]
fn workspaces_share_rows_not_dirty_acknowledgements() -> Result<()> {
    let (_tmp, lib) = fixture()?;
    scan(&lib, "", false)?;
    scan(&lib, "音乐", false)?;
    let (old, _) = scan(&lib, "文字", false)?;
    fs::write(lib.path.join("音乐/二/b"), "modified")?;
    fs::remove_file(lib.path.join("文字/文稿"))?;
    lib.note_path("音乐/二/b");
    lib.note_path("文字/文稿");
    let (_, music) = scan(&lib, "音乐", false)?;
    assert_eq!(music.checked, 1);
    let (doc, _) = scan(&lib, "文字", false)?;
    assert_ne!(old.revision, doc.revision);
    assert!(doc.entries.is_empty());
    let (all, stats) = scan(&lib, "", false)?;
    assert_eq!((stats.mode, stats.done, stats.reused), ("delta", 0, 1));
    assert_eq!(hash(&all, "音乐/二/b"), Some(digest("modified")));
    assert_eq!(hash(&all, "文字/文稿"), None);
    Ok(())
}

#[test]
fn on_demand_delta_and_recovery_on_missed_events() -> Result<()> {
    let (_tmp, lib) = fixture()?;
    scan(&lib, "音乐", false)?;
    fs::write(lib.path.join("音乐/一/a"), "change")?;
    lib.note_path("音乐/一/a");
    let (page, status) = scan(&lib, "音乐", false)?;
    assert_eq!((status.mode, status.checked, status.done), ("delta", 1, 1));
    assert_eq!(hash(&page, "音乐/一/a"), Some(digest("change")));
    fs::remove_file(lib.path.join("音乐/二/b"))?;
    lib.scans
        .lock()
        .unwrap()
        .get_mut("音乐")
        .unwrap()
        .last_audit -= MAX_AUDIT_AGE;
    let (page, status) = scan(&lib, "音乐", false)?;
    assert_eq!((status.mode, status.reused, status.bytes), ("audit", 1, 0));
    assert_eq!(hash(&page, "音乐/二/b"), None);
    lib.notify(Ok(Event::default().set_flag(Flag::Rescan)));
    fs::write(lib.path.join("音乐/一/a"), "lost")?;
    let (page, status) = scan(&lib, "音乐", false)?;
    assert_eq!((status.mode, status.done), ("audit", 1));
    assert_eq!(hash(&page, "音乐/一/a"), Some(digest("lost")));
    assert_eq!(scan(&lib, "音乐", false)?.1.mode, "audit");
    Ok(())
}

#[test]
fn restart_persists_hashes_and_rechecks_metadata() -> Result<()> {
    let (tmp, lib) = fixture()?;
    scan(&lib, "音乐", false)?;
    drop(lib);
    let lib = Library::new("test", tmp.path().join("root"), tmp.path().join("index"))?;
    lib.journal().watching = true;
    let (_, s) = scan(&lib, "音乐", false)?;
    assert_eq!((s.mode, s.reused, s.done, s.bytes), ("audit", 2, 0, 0));
    for i in 0..4200 {
        lib.note_path(&format!("音乐/x{i}"));
    }
    assert_eq!(scan(&lib, "音乐", false)?.1.mode, "audit");
    Ok(())
}

#[test]
fn cancelled_or_failed_scan_does_not_lose_events() -> Result<()> {
    let (_t, lib) = fixture()?;
    scan(&lib, "音乐", false)?;
    fs::write(lib.path.join("音乐/一/a"), "after")?;
    lib.note_path("音乐/一/a");
    let stop = Meter::default();
    stop.cancel();
    assert!(
        lib.page_metered(
            Cursor {
                folder: "音乐".into(),
                ..Default::default()
            },
            &stop
        )
        .is_err()
    );
    let (page, s) = scan(&lib, "音乐", false)?;
    assert_eq!(s.done, 1);
    assert_eq!(hash(&page, "音乐/一/a"), Some(digest("after")));
    let f = lib.path.join("音乐/二");
    fs::rename(&f, lib.path.join("音乐/三"))?;
    lib.note_path("音乐/二");
    lib.note_path("音乐/三");
    let db = open_db(&lib.data.join("index.sqlite3"))?;
    db.execute_batch(
        "CREATE TRIGGER fail BEFORE INSERT ON files BEGIN SELECT RAISE(ABORT,'fail'); END;",
    )?;
    assert!(scan(&lib, "音乐", false).is_err());
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM files WHERE path='音乐/二/b'",
            [],
            |r| r.get::<_, u32>(0)
        )?,
        1
    );
    db.execute_batch("DROP TRIGGER fail;")?;
    let (page, _) = scan(&lib, "音乐", false)?;
    assert_eq!(hash(&page, "音乐/二/b"), None);
    assert_eq!(hash(&page, "音乐/三/b"), Some(digest("two")));
    Ok(())
}

#[test]
fn pending_notifications_do_not_break_page_cursor() -> Result<()> {
    let (_t, lib) = fixture()?;
    for i in 0..520 {
        fs::write(lib.path.join(format!("文字/{i:04}")), "x")?;
    }
    let (first, _) = scan(&lib, "文字", false)?;
    assert!(first.more);
    fs::remove_file(lib.path.join("文字/0519"))?;
    lib.note_path("文字/0519");
    let next = lib.page(Cursor {
        folder: "文字".into(),
        revision: Some(first.revision),
        after: Some(first.entries.last().unwrap().path.clone()),
        full: false,
    })?;
    assert_eq!(next.entries.len(), 9);
    let (updated, s) = scan(&lib, "文字", false)?;
    assert_eq!(s.mode, "delta");
    assert_ne!(next.revision, updated.revision);
    Ok(())
}

#[test]
fn thousand_tracks_one_edit() -> Result<()> {
    let (_t, lib) = fixture()?;
    for i in 0..1022 {
        fs::write(lib.path.join(format!("音乐/二/曲目{i:04}")), "sound")?;
    }
    let (_, cold) = scan(&lib, "音乐", false)?;
    let (_, warm) = scan(&lib, "音乐", false)?;
    fs::write(lib.path.join("音乐/二/曲目0100"), "other")?;
    lib.notify(Ok(
        Event::new(EventKind::Modify(ModifyKind::Any)).add_path(lib.path.join("音乐/二/曲目0100"))
    ));
    let (_, delta) = scan(&lib, "音乐", false)?;
    assert_eq!(
        (
            cold.checked,
            cold.done,
            warm.checked,
            warm.done,
            delta.checked,
            delta.done,
            delta.bytes
        ),
        (1024, 1024, 0, 0, 1, 1, 5)
    );
    println!(
        "1024 tracks: initial {}/{}, warm {}/{}, edit {}/{} (checked/hashed)",
        cold.checked, cold.done, warm.checked, warm.done, delta.checked, delta.done
    );
    Ok(())
}
#[test]
fn unannounced_new_scope_cannot_leave_orphan_rows() -> Result<()> {
    let (_t, lib) = fixture()?;
    scan(&lib, "", false)?;
    fs::create_dir(lib.path.join("新项目"))?;
    fs::write(lib.path.join("新项目/a"), "ok")?;
    scan(&lib, "新项目", false)?;
    let (all, _) = scan(&lib, "", false)?;
    assert_eq!(hash(&all, "新项目"), Some("folder".into()));
    assert_eq!(hash(&all, "新项目/a"), Some(digest("ok")));
    Ok(())
}

#[test]
fn pending_events_stay_in_memory_until_the_requested_scope_is_compared() -> Result<()> {
    let (_home, lib) = fixture()?;
    scan(&lib, "音乐", false)?;
    scan(&lib, "文字", false)?;
    let db = open_db(&lib.data.join("index.sqlite3"))?;
    let stored = || {
        db.query_row(
            "SELECT hash FROM files WHERE path='音乐/一/a'",
            [],
            |r| r.get::<_, String>(0),
        )
    };
    let path = lib.path.join("音乐/一/a");
    fs::write(&path, "second")?;
    for _ in 0..10 {
        lib.notify(Ok(
            Event::new(EventKind::Modify(ModifyKind::Any)).add_path(path.clone())
        ));
    }
    assert_eq!(stored()?, digest("one"));
    assert_eq!(scan(&lib, "文字", false)?.1.mode, "cached");
    assert_eq!(
        stored()?,
        digest("one"),
        "another scope flushed a pending event"
    );
    let (_, delta) = scan(&lib, "音乐", false)?;
    assert_eq!((delta.mode, delta.checked, delta.done), ("delta", 1, 1));
    assert_eq!(stored()?, digest("second"));
    assert_eq!(scan(&lib, "音乐", false)?.1.mode, "cached");
    Ok(())
}

#[test]
fn age_is_only_checked_on_request_and_delta_does_not_extend_it() -> Result<()> {
    let (_home, lib) = fixture()?;
    scan(&lib, "音乐", false)?;
    let last = {
        let mut scopes = lib.scans.lock().unwrap();
        let s = scopes.get_mut("音乐").unwrap();
        s.last_audit -= Duration::from_secs(60);
        s.last_audit
    };
    assert_eq!(scan(&lib, "音乐", false)?.1.mode, "cached");
    lib.note_path("音乐/一/a");
    assert_eq!(scan(&lib, "音乐", false)?.1.mode, "delta");
    {
        let mut scopes = lib.scans.lock().unwrap();
        let s = scopes.get_mut("音乐").unwrap();
        assert_eq!(s.last_audit, last);
        s.last_audit -= MAX_AUDIT_AGE;
    }
    // No notification: an overdue foreground audit must catch this edit.
    fs::write(lib.path.join("音乐/二/b"), "missed")?;
    let (page, audit) = scan(&lib, "音乐", false)?;
    assert_eq!(
        (
            audit.mode,
            audit.checked,
            audit.reused,
            audit.done,
            audit.bytes
        ),
        ("audit", 2, 1, 1, 6)
    );
    assert_eq!(hash(&page, "音乐/二/b"), Some(digest("missed")));
    assert_eq!(scan(&lib, "音乐", false)?.1.mode, "cached");
    Ok(())
}

#[test]
fn expired_scope_does_not_start_an_audit_in_the_middle_of_pagination() -> Result<()> {
    let (_home, lib) = fixture()?;
    for i in 0..515 {
        fs::write(lib.path.join(format!("文字/{i:04}")), "a")?;
    }
    let (first, _) = scan(&lib, "文字", false)?;
    lib.scans
        .lock()
        .unwrap()
        .get_mut("文字")
        .unwrap()
        .last_audit -= MAX_AUDIT_AGE;
    fs::remove_file(lib.path.join("文字/0514"))?;
    let second = lib.page(Cursor {
        folder: "文字".into(),
        after: Some(first.entries.last().unwrap().path.clone()),
        revision: Some(first.revision.clone()),
        full: false,
    })?;
    assert_eq!(second.revision, first.revision);
    assert_eq!(hash(&second, "文字/0514"), Some(digest("a")));
    let (next, s) = scan(&lib, "文字", false)?;
    assert_eq!((s.mode, s.checked, s.bytes), ("audit", 515, 0));
    assert_ne!(next.revision, first.revision);
    Ok(())
}
