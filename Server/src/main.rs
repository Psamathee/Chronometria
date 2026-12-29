mod account;
mod api;
mod index;
mod storage;
mod web;

use anyhow::{Context, Result, ensure};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{RngCore, rngs::OsRng};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    net::SocketAddr,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Semaphore;

const LIMIT: u64 = 32 << 30;
const CARD: &str = "Chronometria.txt";
type Shared = Arc<Server>;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn secret(n: usize) -> String {
    let mut bytes = vec![0; n];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}
fn digest(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data.as_ref()))
}

fn open_db(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY;")?;
    Ok(db)
}
fn write_new(path: &Path, contents: &str) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(contents.as_bytes())?;
    f.sync_all()?;
    Ok(())
}
fn read_small(path: &Path) -> Result<String> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = f.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= 2048,
        "invalid identity file"
    );
    let mut s = String::new();
    f.take(2049).read_to_string(&mut s)?;
    Ok(s)
}

struct Server {
    state: PathBuf,
    books: BTreeMap<String, Arc<index::Library>>,
    attempts: Mutex<[(i64, u32); 2]>,
    passwords: Arc<Semaphore>,
    scans: Arc<Semaphore>,
    transfers: Arc<Semaphore>,
}
impl Server {
    fn db(&self) -> Result<Connection> {
        open_db(&self.state.join("accounts.sqlite3"))
    }
    fn start(parent: &Path, state: &Path, selection: &str) -> Result<Shared> {
        let parent = parent.canonicalize()?;
        fs::create_dir_all(state)?;
        let state = state.canonicalize()?;
        ensure!(
            parent.is_dir() && !state.starts_with(&parent) && !parent.starts_with(&state),
            "separate /libraries and /data"
        );
        let libraries: Vec<_> = selection.split(',').map(str::trim).collect();
        let mut names = HashSet::new();
        for &name in &libraries {
            ensure!(
                storage::valid(name)
                    && !name.contains('/')
                    && name != "*"
                    && names.insert(name.to_lowercase()),
                "invalid or duplicate library"
            );
            ensure!(
                parent.join(name).symlink_metadata()?.is_dir(),
                "expected a real library directory"
            );
        }
        account::preflight(&state, &parent, &libraries)?;
        let mut server = Server {
            state,
            books: BTreeMap::new(),
            attempts: Mutex::new([(0, 0); 2]),
            passwords: Arc::new(Semaphore::new(1)),
            scans: Arc::new(Semaphore::new(2)),
            transfers: Arc::new(Semaphore::new(6)),
        };
        account::init(&server)?;
        let db = server.db()?;
        for name in libraries {
            let path = parent.join(name);
            let id = account::bind(&db, &path, name)?;
            let data = server.state.join("libraries").join(&id);
            let lib = index::Library::new(name, path, data)?;
            ensure!(
                server.books.insert(id, Arc::new(lib)).is_none(),
                "duplicate ID"
            );
        }
        Ok(Arc::new(server))
    }
    fn limited(&self, slot: usize) -> bool {
        let mut guard = self.attempts.lock().unwrap_or_else(|p| p.into_inner());
        let (minute, count) = &mut guard[slot];
        if *minute != now() / 60 {
            *minute = now() / 60;
            *count = 0;
        }
        *count = count.saturating_add(1);
        *count > 20
    }
}

fn router(server: Shared) -> Router {
    Router::new()
        .route("/", get(web::home).post(web::submit))
        .route(
            "/health",
            get(|| async {
                (
                    [
                        ("x-chrono-protocol", "2"),
                        ("x-chrono-version", env!("CARGO_PKG_VERSION")),
                    ],
                    "ok",
                )
            }),
        )
        .route("/v2/pair", post(api::pair))
        .route("/v2/folders", get(api::folders))
        .route("/v2/index", post(api::index))
        .route("/v2/absent", post(api::absent))
        .route(
            "/v2/file",
            get(api::download).put(api::upload).delete(api::remove),
        )
        .layer(DefaultBodyLimit::max(16384))
        .layer(axum::middleware::from_fn(web::headers))
        .with_state(server)
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    // No application files are world-readable, including staging files and WALs.
    unsafe {
        libc::umask(0o077);
    }
    let root = PathBuf::from(env::var_os("CHRONO_ROOT").unwrap_or_else(|| "/libraries".into()));
    let state = PathBuf::from(env::var_os("CHRONO_STATE").unwrap_or_else(|| "/data".into()));
    let addr: SocketAddr = env::var("CHRONO_LISTEN")
        .unwrap_or_else(|_| "127.0.0.1:18767".into())
        .parse()?;
    let args: Vec<_> = env::args().skip(1).collect();
    if !args.is_empty() {
        return account::command(&state, &args);
    }
    let srv = Server::start(
        &root,
        &state,
        &env::var("LIBRARIES").context("set LIBRARIES")?,
    )?;
    let _watchers = index::watch(&srv);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!(
        "Chronometria {} · {} libraries · {}",
        env!("CARGO_PKG_VERSION"),
        srv.books.len(),
        listener.local_addr()?
    );
    axum::serve(listener, router(srv))
        .with_graceful_shutdown(async {
            let mut term =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                    .expect("SIGTERM");
            tokio::select! {_=term.recv()=>{},_=tokio::signal::ctrl_c()=>{}}
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
