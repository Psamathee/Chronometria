use super::*;
use crate::{
    index::Cursor,
    storage::{Plan, Stage},
};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    response::Response,
};
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use std::os::unix::fs::symlink;
use tempfile::TempDir;
use tower::ServiceExt;

fn fixture() -> Result<(TempDir, Shared, String)> {
    let t = tempfile::tempdir()?;
    let root = t.path().join("root");
    for name in ["A", "冬夏", "other"] {
        fs::create_dir_all(root.join(name))?;
    }
    let srv = Server::start(&root, &t.path().join("data"), "A,冬夏")?;
    let id = srv
        .books
        .iter()
        .find(|(_, v)| v.name == "A")
        .unwrap()
        .0
        .clone();
    Ok((t, srv, id))
}

#[test]
fn single_use_and_expiry() -> Result<()> {
    let (t, s, id) = fixture()?;
    assert!(!t.path().join("root/other").join(CARD).exists());
    let db = s.db()?;
    let code = account::invite(&s, &id)?;
    assert!(!read_small(&t.path().join("root/A").join(CARD))?.contains(&code));
    let pair = || account::Pair {
        device: "Mac".into(),
        invite: code.clone(),
    };
    let grant = account::redeem(&s, pair())?;
    assert!(account::redeem(&s, pair()).is_err());
    assert_eq!(account::authorized(&s, &grant.token)?.name, "A");
    db.execute("DELETE FROM devices WHERE id=?", [grant.id])?;
    assert!(account::authorized(&s, &grant.token).is_err());
    let code = account::invite(&s, &id)?;
    db.execute("UPDATE invites SET expires=0", [])?;
    assert!(
        account::redeem(
            &s,
            account::Pair {
                device: "Mac".into(),
                invite: code
            }
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn concurrent_redemption() -> Result<()> {
    let (_t, s, id) = fixture()?;
    let code = account::invite(&s, &id)?;
    let joins: Vec<_> = (0..4)
        .map(|_| {
            let srv = s.clone();
            let invite = code.clone();
            std::thread::spawn(move || {
                account::redeem(
                    &srv,
                    account::Pair {
                        device: "Mac".into(),
                        invite,
                    },
                )
                .is_ok()
            })
        })
        .collect();
    assert_eq!(
        joins
            .into_iter()
            .map(|j| j.join().unwrap())
            .filter(|ok| *ok)
            .count(),
        1
    );
    Ok(())
}

#[test]
fn setup_and_session() -> Result<()> {
    let (_t, s, _id) = fixture()?;
    let file = s.state.join("Setup.txt");
    let code = read_small(&file)?;
    let password = "example-for-tests-only";
    assert!(account::login(&s, "admin", password, Some("bad")).is_err());
    let session = account::login(&s, "admin", password, Some(&code))?;
    assert!(!file.exists());
    assert!(account::login(&s, "admin", password, Some(&code)).is_err());
    assert!(account::session_ok(&s.db()?, &session)?);
    assert!(account::login(&s, "admin", "wrong-test-password", None).is_err());
    assert!(account::login(&s, "admin", password, None).is_ok());
    Ok(())
}

#[test]
fn identity_mismatch() -> Result<()> {
    let (t, s, _) = fixture()?;
    let root = t.path().join("root");
    let p = root.join("A").join(CARD);
    fs::write(&p, "do not replace")?;
    assert!(Server::start(&root, &s.state, "A").is_err());
    assert_eq!(fs::read_to_string(p)?, "do not replace");
    Ok(())
}

fn plan(path: &str, text: &str, previous: Option<&str>) -> Plan {
    Plan {
        folder: None,
        path: path.into(),
        hash: digest(text),
        size: text.len() as u64,
        time: 1798000000123456789,
        previous: previous.map(digest),
    }
}

#[test]
fn atomic_writes_and_versions() -> Result<()> {
    let (t, s, id) = fixture()?;
    let book = &s.books[&id];
    let file = t.path().join("root/A/note");
    let mut partial = Stage::create(book, plan("note", "abc", None))?;
    partial.push(b"ab")?;
    assert!(partial.commit(book).is_err());
    assert!(!file.exists());
    let mut pending = Stage::create(book, plan("note", "abc", None))?;
    pending.push(b"abc")?;
    assert!(book.page(Cursor::default())?.entries.is_empty());
    fs::write(&file, "other")?;
    assert!(pending.commit(book).is_err());
    let mut stale = Stage::create(book, plan("note", "abc", Some("old")))?;
    stale.push(b"abc")?;
    assert!(stale.commit(book).is_err());
    assert_eq!(fs::read_to_string(&file)?, "other");
    let mut valid = Stage::create(book, plan("note", "abc", Some("other")))?;
    valid.push(b"abc")?;
    valid.commit(book)?;
    assert_eq!(fs::read_to_string(&file)?, "abc");
    assert!(
        fs::read_dir(book.data.join("Versions"))?
            .flatten()
            .any(|e| fs::read_to_string(e.path().join("note")).ok().as_deref() == Some("other"))
    );
    Ok(())
}

#[test]
fn reject_unsafe_paths() -> Result<()> {
    let (t, s, id) = fixture()?;
    let lib = &s.books[&id];
    symlink(t.path().join("root/other"), t.path().join("root/A/link"))?;
    for name in [
        "link/file",
        "../file",
        "x/./file",
        "/absolute",
        "bad\\path",
        "a//b",
        ".secret",
        "Chronometria.txt",
        "X/CHRONOMETRIA.TXT",
    ] {
        assert!(Stage::create(lib, plan(name, "x", None)).is_err(), "{name}");
    }
    assert!(lib.page(Cursor::default())?.entries.is_empty());
    Ok(())
}

#[test]
fn pagination_and_pruning() -> Result<()> {
    let (t, s, id) = fixture()?;
    let lib = &s.books[&id];
    for i in 0..514 {
        fs::write(t.path().join(format!("root/A/{i:04}")), b"a")?;
    }
    let a = lib.page(Cursor::default())?;
    assert!(a.more);
    assert_eq!(a.entries.len(), 512);
    let next = || Cursor {
        full: false,
        folder: String::new(),
        revision: Some(a.revision.clone()),
        after: Some(a.entries[511].path.clone()),
    };
    assert_eq!(lib.page(next())?.entries.len(), 2);
    assert_eq!(a.revision, lib.page(Cursor::default())?.revision);
    fs::remove_file(t.path().join("root/A/0001"))?;
    fs::write(t.path().join("root/A/0000"), b"changed")?;
    lib.invalidate();
    let b = lib.page(Cursor::default())?;
    assert_ne!(a.revision, b.revision);
    assert!(lib.page(next()).is_err());
    assert_eq!(b.entries[0].file.hash, digest("changed"));
    assert_eq!(b.entries[1].path, "0002");
    Ok(())
}

async fn index_page(response: Response) -> Result<Value> {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "application/x-ndjson");
    let body = to_bytes(response.into_body(), 1 << 20).await?;
    let mut last: Value =
        serde_json::from_str(std::str::from_utf8(&body)?.lines().next_back().unwrap())?;
    assert_eq!(last["progress"]["phase"], "ready");
    assert!(last["page"].is_object());
    Ok(last["page"].take())
}
async fn json_body(response: Response) -> Result<Value> {
    assert_eq!(response.status(), StatusCode::OK);
    Ok(serde_json::from_slice(
        &to_bytes(response.into_body(), 1 << 20).await?,
    )?)
}
#[tokio::test]
async fn swift_wire() -> Result<()> {
    let (t, s, id) = fixture()?;
    let code = account::invite(&s, &id)?;
    let app = router(s);
    let req = |method: &str, url: &str| Request::builder().method(method).uri(url);
    let pair = req("POST", "/v3/pair")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"device":"Mac","invite":code}).to_string(),
        ))?;
    let grant = json_body(app.clone().oneshot(pair).await?).await?;
    assert_eq!(grant["library"], "A");
    let auth = format!("Bearer {}", grant["token"].as_str().unwrap());
    let path = "档案/材料 + 修订&说明#1.txt";
    let hash = digest("abc");
    let file = |method: &str| {
        req(method, "/v3/file")
            .header("authorization", &auth)
            .header("x-chrono-path", STANDARD.encode(path))
    };
    let put = file("PUT")
        .header("if-none-match", "*")
        .header("x-chrono-sha256", &hash)
        .header("x-chrono-size", "3")
        .header("x-chrono-mtime", "1798000000123456789")
        .body(Body::from("abc"))?;
    assert_eq!(
        app.clone().oneshot(put).await?.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        fs::read_to_string(t.path().join("root/A").join(path))?,
        "abc"
    );
    assert!(!t.path().join("root/冬夏").join(path).exists());
    let index = req("POST", "/v3/index")
        .header("authorization", &auth)
        .header("content-type", "application/json")
        .body(Body::from(r#"{"folder":"","full":true}"#))?;
    let page = index_page(app.clone().oneshot(index).await?).await?;
    assert_eq!(page["entries"][1]["path"], path);
    assert_eq!(page["entries"][1]["file"]["hash"], hash);
    let get = file("GET")
        .header("if-match", format!("\"{hash}\""))
        .body(Body::empty())?;
    let response = app.clone().oneshot(get).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(to_bytes(response.into_body(), 32).await?.as_ref(), b"abc");
    assert_eq!(
        app.oneshot(req("GET", "/v3/folders").body(Body::empty())?)
            .await?
            .status(),
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}

#[tokio::test]
async fn web_grant_and_revocation_survive_restart() -> Result<()> {
    let (t, s, id) = fixture()?;
    let setup = read_small(&s.state.join("Setup.txt"))?;
    let app = router(s.clone());
    let form = |cookie: &str, data: String| {
        Request::post("/")
            .header("cookie", cookie)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(Body::from(data))
    };
    let response = app
        .clone()
        .oneshot(form(
            "",
            format!(
                "action=setup&user=admin&password=only-for-testing&setup={}",
                setup.trim()
            ),
        )?)
        .await?;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let set = response.headers()["set-cookie"].to_str()?;
    assert!(set.contains("Secure") && set.contains("HttpOnly") && set.contains("SameSite=Strict"));
    let cookie = set.split(';').next().unwrap();
    let page = app
        .clone()
        .oneshot(
            Request::get("/")
                .header("cookie", cookie)
                .body(Body::empty())?,
        )
        .await?;
    let html = String::from_utf8(to_bytes(page.into_body(), 65536).await?.to_vec())?;
    let csrf = html
        .split("name=csrf value=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let issue = format!("action=issue&id={id}");
    assert_eq!(
        app.clone()
            .oneshot(form(cookie, issue.clone())?)
            .await?
            .status(),
        StatusCode::FORBIDDEN
    );
    let issued = app
        .oneshot(form(cookie, format!("{issue}&csrf={csrf}"))?)
        .await?;
    let html = String::from_utf8(to_bytes(issued.into_body(), 65536).await?.to_vec())?;
    let code = html
        .split("<code>")
        .nth(1)
        .unwrap()
        .split('<')
        .next()
        .unwrap();
    let grant = account::redeem(
        &s,
        account::Pair {
            device: "Mac".into(),
            invite: code.into(),
        },
    )?;
    drop(s);
    let restarted = Server::start(&t.path().join("root"), &t.path().join("data"), "A,冬夏")?;
    assert_eq!(account::authorized(&restarted, &grant.token)?.name, "A");
    let app = router(restarted.clone());
    let revoke = format!("action=revoke&id={}&csrf={csrf}", grant.id);
    assert_eq!(
        app.clone()
            .oneshot(form(cookie, revoke.clone())?)
            .await?
            .status(),
        StatusCode::SEE_OTHER
    );
    assert!(account::authorized(&restarted, &grant.token).is_err());
    assert_eq!(
        app.clone()
            .oneshot(form(cookie, format!("action=logout&csrf={csrf}"))?)
            .await?
            .status(),
        StatusCode::SEE_OTHER
    );
    assert_eq!(
        app.oneshot(form(cookie, revoke)?).await?.status(),
        StatusCode::FORBIDDEN
    );
    Ok(())
}

// Exercise the HTTP parser, streamed body and disconnect handling without opening a port.
struct OneConnection(Option<tokio::io::DuplexStream>);
impl axum::serve::Listener for OneConnection {
    type Io = tokio::io::DuplexStream;
    type Addr = ();
    async fn accept(&mut self) -> (Self::Io, ()) {
        match self.0.take() {
            Some(conn) => (conn, ()),
            None => std::future::pending().await,
        }
    }
    fn local_addr(&self) -> std::io::Result<()> {
        Ok(())
    }
}
async fn http_stream(s: &Shared, headers: &str, bytes: &[u8], interrupt: bool) -> Result<Vec<u8>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (mut client, server) = tokio::io::duplex(8192);
    let app = router(s.clone());
    let task =
        tokio::spawn(async move { axum::serve(OneConnection(Some(server)), app).await.unwrap() });
    let mut data = Vec::new();
    tokio::time::timeout(Duration::from_secs(15), async {
        client.write_all(headers.as_bytes()).await?;
        client.write_all(bytes).await?;
        if interrupt {
            client.shutdown().await?;
        }
        client.read_to_end(&mut data).await?;
        Ok::<_, std::io::Error>(())
    })
    .await??;
    task.abort();
    Ok(data)
}

#[tokio::test]
async fn streamed_http_interruption_and_recovery() -> Result<()> {
    let (t, s, id) = fixture()?;
    let grant = account::redeem(
        &s,
        account::Pair {
            device: "Mac".into(),
            invite: account::invite(&s, &id)?,
        },
    )?;
    let payload = b"abcdef".repeat(400000);
    let hash = digest(&payload);
    let path = "材料/项目文件";
    let target = t.path().join("root/A").join(path);
    let common = format!(
        "Host: localhost\r\nConnection: close\r\nAuthorization: Bearer {}\r\nX-Chrono-Path: {}\r\n",
        grant.token,
        STANDARD.encode(path)
    );
    let put = format!(
        "PUT /v3/file HTTP/1.1\r\n{common}If-None-Match: *\r\nX-Chrono-SHA256: {hash}\r\nX-Chrono-Size: {0}\r\nX-Chrono-Mtime: 1798000000123456789\r\nContent-Length: {0}\r\n\r\n",
        payload.len()
    );
    http_stream(&s, &put, &payload[..70000], true).await?;
    let all = tokio::time::timeout(Duration::from_secs(5), s.transfers.acquire_many(6)).await??;
    assert!(!target.exists());
    assert!(fs::read_dir(target.parent().unwrap())?.next().is_none());
    drop(all);
    let response = http_stream(&s, &put, &payload, false).await?;
    assert!(response.starts_with(b"HTTP/1.1 204 "));
    assert_eq!(fs::read(&target)?, payload);
    let get = format!("GET /v3/file HTTP/1.1\r\n{common}If-Match: \"{hash}\"\r\n\r\n");
    let data = http_stream(&s, &get, &[], false).await?;
    assert!(data.starts_with(b"HTTP/1.1 200 "));
    assert!(data.ends_with(&payload));
    Ok(())
}

#[test]
fn preflight_rejects_old_state_before_initialization() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("root");
    let state = tmp.path().join("state");
    fs::create_dir_all(root.join("Fresh"))?;
    fs::create_dir_all(root.join("Old"))?;
    fs::create_dir_all(&state)?;
    let old = root.join("Old").join(CARD);
    fs::write(&old, "old identity")?;
    assert!(Server::start(&root, &state, "Fresh,Old").is_err());
    assert_eq!(fs::read_dir(&state)?.count(), 0);
    assert!(!root.join("Fresh").join(CARD).exists());
    assert_eq!(fs::read_to_string(old)?, "old identity");
    for filename in ["account.json", "Setup.txt"] {
        let marker = state.join(filename);
        fs::write(&marker, "preserve")?;
        assert!(Server::start(&root, &state, "Fresh").is_err());
        assert_eq!(fs::read_dir(&state)?.count(), 1);
        assert_eq!(fs::read_to_string(&marker)?, "preserve");
        assert!(!root.join("Fresh").join(CARD).exists());
        fs::remove_file(marker)?;
    }
    Ok(())
}

#[test]
fn check_registered_libraries_before_adding_another() -> Result<()> {
    let (tmp, server, _) = fixture()?;
    let root = tmp.path().join("root");
    fs::write(root.join("A").join(CARD), "changed identity")?;
    assert!(Server::start(&root, &server.state, "other,A").is_err());
    assert!(!root.join("other").join(CARD).exists());
    assert_eq!(
        server
            .db()?
            .query_row("SELECT count(*) FROM books", [], |r| r.get::<_, i64>(0))?,
        2
    );
    Ok(())
}

#[tokio::test]
async fn health_reports_protocol_without_credentials() -> Result<()> {
    let (_tmp, server, _) = fixture()?;
    let response = router(server)
        .oneshot(Request::get("/health").body(Body::empty())?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["x-chrono-protocol"], "3");
    assert_eq!(
        response.headers()["x-chrono-version"],
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(to_bytes(response.into_body(), 16).await?.as_ref(), b"ok");
    Ok(())
}

#[test]
fn scoped_index_limits_walk_pruning_and_cursors() -> Result<()> {
    let (tmp, server, id) = fixture()?;
    let lib = &server.books[&id];
    let root = tmp.path().join("root/A");
    let selected = "报告_%";
    let sibling = "报告_%0";
    for name in [selected, sibling, "报告AB"] {
        fs::create_dir(root.join(name))?;
        fs::write(root.join(name).join("说明"), name)?;
    }
    let scope = |name: &str| Cursor {
        folder: name.into(),
        ..Default::default()
    };
    let first = lib.page(scope(selected))?;
    assert_eq!(first.entries.len(), 1);
    assert_eq!(first.entries[0].path, "报告_%/说明");
    let db = open_db(&lib.data.join("index.sqlite3"))?;
    let indexed = || db.query_row("SELECT count(*) FROM files", [], |row| row.get::<_, i64>(0));
    assert_eq!(indexed()?, 1, "did not walk the rest of the library");
    let all = lib.page(Cursor::default())?;
    assert_eq!(all.entries.len(), 6);
    let a = lib.page(scope(selected))?;
    let b = lib.page(scope(sibling))?;
    let next = |name: &str, page: &index::Page| Cursor {
        revision: Some(page.revision.clone()),
        after: Some(page.entries[0].path.clone()),
        ..scope(name)
    };
    assert!(lib.page(next(selected, &a)).is_ok());
    assert!(lib.page(next(selected, &b)).is_err());
    assert!(
        lib.page(Cursor {
            after: Some("报告_%0/说明".into()),
            ..next(selected, &a)
        })
        .is_err()
    );
    fs::remove_file(root.join(selected).join("说明"))?;
    lib.invalidate();
    let empty = lib.page(scope(selected))?;
    assert!(empty.entries.is_empty());
    assert_eq!(empty.folder, selected);
    assert_eq!(indexed()?, 5, "only the selected subtree should be pruned");
    assert!(lib.page(next(selected, &a)).is_err());
    assert!(lib.page(next("", &all)).is_err());
    assert!(lib.page(next(sibling, &b)).is_ok());
    assert_eq!(
        lib.page(scope(sibling))?.entries[0].file.hash,
        digest(sibling)
    );
    assert_eq!(lib.page(Cursor::default())?.entries.len(), 5);
    Ok(())
}

#[test]
fn scoped_index_requires_an_existing_top_level_directory() -> Result<()> {
    let (tmp, server, id) = fixture()?;
    let lib = &server.books[&id];
    let root = tmp.path().join("root/A");
    fs::create_dir_all(root.join("dir/child"))?;
    symlink(root.join("dir"), root.join("link"))?;
    fs::write(root.join("file"), "content")?;
    for name in [
        "dir/child",
        "../dir",
        ".",
        "absent",
        "file",
        "link",
        "DIR",
        CARD,
    ] {
        assert!(
            lib.page(Cursor {
                folder: name.into(),
                ..Default::default()
            })
            .is_err(),
            "{name}"
        );
    }
    assert_eq!(
        lib.page(Cursor {
            folder: "dir".into(),
            ..Default::default()
        })?
        .entries
        .len(),
        1
    );
    fs::remove_dir_all(root.join("dir"))?;
    assert!(
        lib.page(Cursor {
            folder: "dir".into(),
            ..Default::default()
        })
        .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn scoped_upload_never_recreates_or_crosses_its_root() -> Result<()> {
    let (tmp, s, id) = fixture()?;
    let root = tmp.path().join("root/A");
    let folder = "材料";
    let grant = account::redeem(
        &s,
        account::Pair {
            device: "Mac".into(),
            invite: account::invite(&s, &id)?,
        },
    )?;
    let app = router(s);
    let auth = format!("Bearer {}", grant.token);
    let put = |name: &str| {
        Request::put("/v3/file")
            .header("authorization", &auth)
            .header("x-chrono-path", STANDARD.encode(name))
            .header("x-chrono-folder", STANDARD.encode(folder))
            .header("if-none-match", "*")
            .header("x-chrono-sha256", digest("ok"))
            .header("x-chrono-size", "2")
            .header("x-chrono-mtime", "0")
            .body(Body::from("ok"))
    };
    let name = "材料/子目录/说明";
    assert_eq!(
        app.clone().oneshot(put(name)?).await?.status(),
        StatusCode::CONFLICT
    );
    assert!(!root.join(folder).exists());
    fs::create_dir(root.join(folder))?;
    assert_eq!(
        app.clone().oneshot(put("材料2/说明")?).await?.status(),
        StatusCode::CONFLICT
    );
    assert!(!root.join("材料2").exists());
    assert_eq!(
        app.clone().oneshot(put(name)?).await?.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(fs::read(root.join(name))?, b"ok");
    let req = Request::post("/v3/index")
        .header("authorization", &auth)
        .header("content-type", "application/json")
        .body(Body::from(json!({"folder":folder,"full":true}).to_string()))?;
    let page = index_page(app.oneshot(req).await?).await?;
    assert_eq!(page["folder"], folder);
    assert_eq!(page["entries"][1]["path"], name);
    Ok(())
}

#[tokio::test]
async fn selective_removal_rechecks_version_scope_and_authorization() -> Result<()> {
    let (tmp, s, id) = fixture()?;
    let lib = &s.books[&id];
    let root = tmp.path().join("root/A");
    let grant = account::redeem(
        &s,
        account::Pair {
            device: "时录".into(),
            invite: account::invite(&s, &id)?,
        },
    )?;
    let app = router(s.clone());
    let remove = |file: &str, version: &str| {
        Request::delete("/v3/file")
            .header("authorization", format!("Bearer {}", grant.token))
            .header("x-chrono-path", STANDARD.encode(file))
            .header("x-chrono-folder", STANDARD.encode("文档"))
            .header("if-match", format!("\"{version}\""))
            .body(Body::empty())
    };
    let absent = |file: &str| {
        Request::post("/v3/absent")
            .header("authorization", format!("Bearer {}", grant.token))
            .header("x-chrono-path", STANDARD.encode(file))
            .header("x-chrono-folder", STANDARD.encode("文档"))
            .body(Body::empty())
    };
    let name = "文档/资料/乙.docx";
    fs::create_dir_all(root.join("文档/资料"))?;
    fs::write(root.join(name), "original")?;
    fs::write(root.join("文档/资料/.hidden"), "keep")?;
    fs::write(root.join("other"), "original")?;
    symlink(root.join("other"), root.join("文档/link"))?;
    let hash = digest("original");
    let _ = lib.page(Cursor::default())?;
    for invalid in ["other", "文档/link", "文档/资料"] {
        assert_eq!(
            app.clone().oneshot(remove(invalid, &hash)?).await?.status(),
            StatusCode::CONFLICT
        );
    }
    for existing in [name, "other", "文档/link", "文档/link/child"] {
        assert_eq!(
            app.clone().oneshot(absent(existing)?).await?.status(),
            StatusCode::CONFLICT
        );
    }
    assert_eq!(
        app.clone()
            .oneshot(remove(name, &digest("stale"))?)
            .await?
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(fs::read(root.join(name))?, b"original");
    assert_eq!(
        app.clone().oneshot(remove(name, &hash)?).await?.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.clone().oneshot(absent(name)?).await?.status(),
        StatusCode::NO_CONTENT
    );
    assert!(!root.join(name).exists());
    assert!(
        lib.page(Cursor::default())?
            .entries
            .iter()
            .all(|e| e.path != name)
    );
    assert!(
        fs::read_dir(lib.data.join("Versions"))?
            .flatten()
            .any(|e| fs::read(e.path().join(name)).ok().as_deref() == Some(b"original"))
    );
    assert_eq!(
        app.clone()
            .oneshot(remove("文档/资料", "folder")?)
            .await?
            .status(),
        StatusCode::OK
    );
    assert_eq!(fs::read(root.join("文档/资料/.hidden"))?, b"keep");
    fs::remove_file(root.join("文档/资料/.hidden"))?;
    assert_eq!(
        app.clone()
            .oneshot(remove("文档/资料", "folder")?)
            .await?
            .status(),
        StatusCode::NO_CONTENT
    );
    assert!(!root.join("文档/资料").exists());
    fs::write(root.join("文档/file"), "original")?;
    s.db()?
        .execute("DELETE FROM devices WHERE id=?", [grant.id])?;
    assert_eq!(
        app.oneshot(remove("文档/file", &hash)?).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(fs::read(root.join("文档/file"))?, b"original");
    Ok(())
}

#[test]
fn removal_aborts_on_concurrent_edit_or_revocation() -> Result<()> {
    let (tmp, s, id) = fixture()?;
    let lib = &s.books[&id];
    let f = tmp.path().join("root/A/doc");
    fs::write(&f, "old")?;
    assert!(
        storage::remove_item(lib, "doc", None, &digest("old"), || anyhow::bail!(
            "revoked"
        ))
        .is_err()
    );
    assert_eq!(fs::read(&f)?, b"old");
    assert!(
        storage::remove_item(lib, "doc", None, &digest("old"), || {
            fs::write(&f, "new")?;
            Ok(())
        })
        .is_err()
    );
    assert_eq!(fs::read(&f)?, b"new");
    Ok(())
}

#[tokio::test]
async fn streaming_index_is_scoped_and_authenticated() -> Result<()> {
    let (t, server, id) = fixture()?;
    let grant = account::redeem(
        &server,
        account::Pair {
            device: "progress".into(),
            invite: account::invite(&server, &id)?,
        },
    )?;
    let app = router(server.clone());
    let r = t.path().join("root/A");
    fs::create_dir(r.join("音乐"))?;
    fs::write(r.join("音乐/曲目"), "hello")?;
    fs::write(r.join("other"), "private")?;
    let req = |token: &str, folder: &str| {
        Request::post("/v3/index")
            .header("accept", "application/x-ndjson")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(json!({"folder":folder,"full":true}).to_string()))
    };
    assert_eq!(
        app.clone().oneshot(req("invalid", "音乐")?).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    let res = app.clone().oneshot(req(&grant.token, "音乐")?).await?;
    assert_eq!(res.headers()["content-type"], "application/x-ndjson");
    assert_eq!(res.headers()["x-accel-buffering"], "no");
    let bytes = to_bytes(res.into_body(), 1 << 20).await?;
    let lines: Vec<Value> = std::str::from_utf8(&bytes)?
        .lines()
        .map(serde_json::from_str)
        .collect::<std::result::Result<_, _>>()?;
    assert!(lines.len() >= 2);
    assert!(lines[0].get("progress").is_some() && lines[0].get("page").is_none());
    let last = lines.last().unwrap();
    assert_eq!(last["progress"]["mode"], "full");
    assert_eq!(last["progress"]["bytes"], 5);
    assert_eq!(last["page"]["entries"][0]["path"], "音乐/曲目");
    assert!(!std::str::from_utf8(&bytes)?.contains("other"));
    let failed = app.oneshot(req(&grant.token, "absent")?).await?;
    let bytes = to_bytes(failed.into_body(), 1 << 20).await?;
    let end: Value = serde_json::from_str(std::str::from_utf8(&bytes)?.lines().last().unwrap())?;
    assert!(end.get("page").is_none() && end.get("error").is_some());
    Ok(())
}
