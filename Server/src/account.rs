use super::*;
use argon2::{
    Argon2, PasswordHasher, PasswordVerifier,
    password_hash::{PasswordHash, SaltString},
};
use rusqlite::{OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

pub fn init(server: &Server) -> Result<()> {
    let db = server.db()?;
    db.execute_batch("PRAGMA journal_mode=WAL;
        CREATE TABLE IF NOT EXISTS admin(id INTEGER PRIMARY KEY CHECK(id=1),name TEXT NOT NULL, verifier TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS books(id TEXT PRIMARY KEY,name TEXT UNIQUE NOT NULL);
        CREATE TABLE IF NOT EXISTS sessions(hash TEXT PRIMARY KEY,expires INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS invites(hash TEXT PRIMARY KEY,book TEXT UNIQUE NOT NULL REFERENCES books(id),expires INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS devices(id TEXT PRIMARY KEY,hash TEXT UNIQUE NOT NULL,book TEXT NOT NULL REFERENCES books(id),name TEXT NOT NULL,created INTEGER NOT NULL);")?;
    let p = server.state.join("Setup.txt");
    if !configured(&db)? {
        if !p.try_exists()? {
            write_new(&p, &format!("{}\n", secret(32)))?;
        }
        ensure!(read_small(&p)?.trim().len() == 43, "invalid Setup.txt");
    }
    Ok(())
}

pub fn configured(db: &Connection) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM admin)", [], |r| r.get(0))?)
}

fn card(name: &str, id: &str) -> String {
    format!("Chronometria 1\nLibrary: {name}\nID: {id}\n")
}

fn binding(db: Option<&Connection>, root: &Path, name: &str) -> Result<Option<String>> {
    let p = root.join(CARD);
    let id: Option<String> = match db {
        Some(db) => db
            .query_row("SELECT id FROM books WHERE name=?", [name], |r| r.get(0))
            .optional()?,
        None => None,
    };
    if let Some(id) = id {
        ensure!(
            id.len() == 22
                && id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
                && read_small(&p).with_context(|| format!("cannot read {name}/{CARD}"))?
                    == card(name, &id),
            "library identity mismatch: {name}"
        );
        return Ok(Some(id));
    }
    match p.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
        Ok(_) => anyhow::bail!(
            "项目库 {name} 已有未登记的 {CARD}。请核对 /data 挂载，或改用独立测试库。未覆盖原文件。"
        ),
    }
}

// Check every selected library before creating a setup token or registering any
// new library. Never import credentials or identity files from another service.
pub fn preflight(state: &Path, root: &Path, names: &[&str]) -> Result<()> {
    let path = state.join("accounts.sqlite3");
    ensure!(
        !state.join("account.json").try_exists()?,
        "检测到旧版 account.json。请为 v2 服务使用独立的 /data 和项目库。"
    );
    let db = if path.try_exists()? {
        ensure!(
            path.symlink_metadata()?.is_file(),
            "invalid accounts.sqlite3"
        );
        Some(Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?)
    } else {
        ensure!(
            !state.join("Setup.txt").try_exists()?,
            "检测到没有对应账号库的 Setup.txt，请核对 /data 挂载。"
        );
        None
    };
    for name in names {
        binding(db.as_ref(), &root.join(name), name)?;
    }
    Ok(())
}

pub fn bind(db: &Connection, root: &Path, name: &str) -> Result<String> {
    if let Some(id) = binding(Some(db), root, name)? {
        return Ok(id);
    }
    let id = secret(16);
    write_new(&root.join(CARD), &card(name, &id))?;
    db.execute("INSERT INTO books VALUES(?,?)", params![id, name])?;
    Ok(id)
}

pub fn login(server: &Server, user: &str, password: &str, setup: Option<&str>) -> Result<String> {
    let mut db = server.db()?;
    let user = user.trim();
    ensure!(
        !user.is_empty()
            && user.len() <= 128
            && !user.chars().any(char::is_control)
            && password.len() <= 512
            && password.chars().count() >= 14,
        "invalid credentials"
    );
    let initial = !configured(&db)?;
    if initial {
        let provided = setup.context("setup required")?.trim();
        ensure!(
            provided.len() == 43
                && digest(provided) == digest(read_small(&server.state.join("Setup.txt"))?.trim()),
            "invalid setup"
        );
        let salt = SaltString::generate(&mut OsRng);
        let hash = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map_err(|_| anyhow::anyhow!("password hashing failed"))?
            .to_string();
        db.execute("INSERT INTO admin VALUES(1,?,?)", params![user, hash])?;
        let _ = fs::remove_file(server.state.join("Setup.txt"));
    } else {
        ensure!(setup.is_none(), "registration closed");
        let (name, hash): (String, String) =
            db.query_row("SELECT name,verifier FROM admin WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let encoded = PasswordHash::new(&hash).map_err(|_| anyhow::anyhow!("invalid verifier"))?;
        ensure!(
            Argon2::default()
                .verify_password(password.as_bytes(), &encoded)
                .is_ok()
                && name == user,
            "invalid credentials"
        );
    }
    let session = secret(32);
    let tx = db.transaction()?;
    tx.execute("DELETE FROM sessions WHERE expires<=?", [now()])?;
    tx.execute(
        "INSERT INTO sessions VALUES(?,?)",
        params![digest(&session), now() + 1800],
    )?;
    tx.commit()?;
    Ok(session)
}

pub fn session_ok(db: &Connection, session: &str) -> Result<bool> {
    Ok(session.len() == 43
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE hash=? AND expires>?)",
            params![digest(session), now()],
            |r| r.get(0),
        )?)
}

pub fn invite(server: &Server, id: &str) -> Result<String> {
    ensure!(server.books.contains_key(id), "library disabled");
    let code = format!("cp2_{}", secret(24));
    server.db()?.execute(
        "INSERT OR REPLACE INTO invites VALUES(?,?,?)",
        params![digest(&code), id, now() + 600],
    )?;
    Ok(code)
}

#[derive(Deserialize)]
pub struct Pair {
    pub device: String,
    pub invite: String,
}
#[derive(Serialize)]
pub struct Grant {
    pub token: String,
    pub library: String,
    pub id: String,
}

pub fn redeem(server: &Server, pair: Pair) -> Result<Grant> {
    let name = pair.device.trim();
    ensure!(
        !name.is_empty()
            && name.len() <= 128
            && !name.chars().any(char::is_control)
            && pair.invite.len() == 36,
        "invalid device"
    );
    let mut db = server.db()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let book: String = tx.query_row(
        "DELETE FROM invites WHERE hash=? AND expires>? RETURNING book",
        params![digest(pair.invite), now()],
        |r| r.get(0),
    )?;
    let library = server.books.get(&book).context("disabled")?.name.clone();
    let token = format!("ct2_{}", secret(32));
    let id = secret(12);
    tx.execute(
        "INSERT INTO devices VALUES(?,?,?,?,?)",
        params![id, digest(&token), book, name, now()],
    )?;
    tx.commit()?;
    Ok(Grant { token, library, id })
}
pub fn authorized(server: &Server, token: &str) -> Result<Arc<index::Library>> {
    ensure!(
        token.len() == 47 && token.starts_with("ct2_"),
        "invalid token"
    );
    let book: String = server.db()?.query_row(
        "SELECT book FROM devices WHERE hash=?",
        [digest(token)],
        |r| r.get(0),
    )?;
    server.books.get(&book).cloned().context("disabled")
}

pub fn command(state: &Path, args: &[String]) -> Result<()> {
    let path = state.join("accounts.sqlite3");
    ensure!(path.is_file(), "start the server first");
    let db = open_db(&path)?;
    match args {
        [cmd] if cmd == "devices" => {
            let mut s=db.prepare("SELECT d.id,b.name,d.name,datetime(d.created,'unixepoch') FROM devices d JOIN books b ON b.id=d.book ORDER BY d.created")?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                println!(
                    "{}\t{}\t{}\t{} UTC",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?
                );
            }
        }
        [cmd, id] if cmd == "revoke" => {
            ensure!(
                db.execute("DELETE FROM devices WHERE id=?", [id])? == 1,
                "device not found"
            );
        }
        _ => anyhow::bail!("usage: chronometria [devices | revoke ID]"),
    }
    Ok(())
}
