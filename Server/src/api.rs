use super::*;
use axum::{
    Json,
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode as Status, header},
    response::{IntoResponse, Response},
};
use base64::engine::general_purpose::STANDARD;
use futures_util::{StreamExt, stream};
use tokio::sync::OwnedSemaphorePermit;
use tokio_util::io::ReaderStream;

type Http<T> = std::result::Result<T, Status>;
fn header<'a>(headers: &'a HeaderMap, name: &str) -> Http<&'a str> {
    let mut values = headers.get_all(name).iter();
    let v = values
        .next()
        .and_then(|v| v.to_str().ok())
        .ok_or(Status::BAD_REQUEST)?;
    if values.next().is_some() {
        return Err(Status::BAD_REQUEST);
    }
    Ok(v)
}
fn token(h: &HeaderMap) -> Http<String> {
    h.get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::to_owned)
        .ok_or(Status::UNAUTHORIZED)
}
fn path(h: &HeaderMap, field: &str) -> Http<String> {
    let decoded = STANDARD
        .decode(header(h, field)?)
        .map_err(|_| Status::BAD_REQUEST)?;
    let path = String::from_utf8(decoded).map_err(|_| Status::BAD_REQUEST)?;
    if !storage::valid(&path) {
        return Err(Status::BAD_REQUEST);
    }
    Ok(path)
}
fn previous(h: &HeaderMap) -> Http<Option<String>> {
    match (
        h.contains_key(header::IF_MATCH),
        h.contains_key(header::IF_NONE_MATCH),
    ) {
        (true, false) => {
            let hash = header(h, "if-match")?
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .filter(|s| storage::is_hash(s))
                .ok_or(Status::BAD_REQUEST)?;
            Ok(Some(hash.into()))
        }
        (false, true) if header(h, "if-none-match")? == "*" => Ok(None),
        _ => Err(Status::PRECONDITION_REQUIRED),
    }
}
async fn worker<T: Send + 'static>(
    status: Status,
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Http<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| Status::INTERNAL_SERVER_ERROR)?
        .map_err(|_| status)
}
async fn resolve(s: &Shared, h: &HeaderMap) -> Http<Arc<index::Library>> {
    let token = token(h)?;
    let s = s.clone();
    worker(Status::UNAUTHORIZED, move || {
        account::authorized(&s, &token)
    })
    .await
}
fn permit(limit: &Arc<Semaphore>) -> Http<OwnedSemaphorePermit> {
    limit
        .clone()
        .try_acquire_owned()
        .map_err(|_| Status::TOO_MANY_REQUESTS)
}

pub async fn pair(
    State(s): State<Shared>,
    Json(pair): Json<account::Pair>,
) -> Http<Json<account::Grant>> {
    if s.limited(1) {
        return Err(Status::TOO_MANY_REQUESTS);
    }
    worker(Status::UNAUTHORIZED, move || account::redeem(&s, pair))
        .await
        .map(Json)
}
pub async fn folders(State(s): State<Shared>, h: HeaderMap) -> Http<Json<Vec<String>>> {
    let lib = resolve(&s, &h).await?;
    let guard = permit(&s.scans)?;
    worker(Status::CONFLICT, move || {
        let _guard = guard;
        lib.folders()
    })
    .await
    .map(Json)
}
// One request owns its scan. Dropping the response cancels the work.
struct StreamScan {
    meter: Arc<index::Meter>,
    task: tokio::task::JoinHandle<Result<index::Page>>,
    started: bool,
}
impl Drop for StreamScan {
    fn drop(&mut self) {
        self.meter.cancel();
    }
}

pub async fn index(
    State(s): State<Shared>,
    h: HeaderMap,
    Json(cursor): Json<index::Cursor>,
) -> Http<Response> {
    let lib = resolve(&s, &h).await?;
    let guard = permit(&s.scans)?;
    let meter = Arc::new(index::Meter::default());
    let work = meter.clone();
    let task = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        lib.page_metered(cursor, &work)
    });
    let job = StreamScan {
        meter,
        task,
        started: false,
    };
    let body = stream::unfold(Some(job), |job| async move {
        use serde_json::json;
        let mut job = job?;
        let result = if job.started {
            tokio::select! {
                r=&mut job.task=>Some(r),
                _=tokio::time::sleep(Duration::from_millis(200))=>None,
            }
        } else {
            job.started = true;
            None
        };
        let message = match &result {
            None => json!({"progress":job.meter.get()}),
            Some(Ok(Ok(page))) => json!({"progress":job.meter.get(),"page":page}),
            Some(_) => json!({"error":"index_changed"}),
        };
        let mut frame = message.to_string();
        frame.push('\n');
        Some((
            Ok::<_, std::convert::Infallible>(frame),
            result.is_none().then_some(job),
        ))
    });
    Ok((
        [
            (header::CONTENT_TYPE, "application/x-ndjson"),
            (header::HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        Body::from_stream(body),
    )
        .into_response())
}
pub async fn download(State(s): State<Shared>, h: HeaderMap) -> Http<Response> {
    let lib = resolve(&s, &h).await?;
    let path = path(&h, "x-chrono-path")?;
    let hash = previous(&h)?.ok_or(Status::PRECONDITION_REQUIRED)?;
    let guard = permit(&s.transfers)?;
    let (file, size) = worker(Status::PRECONDITION_FAILED, move || {
        let f = storage::download(&lib, &path, &hash)?;
        let n = f.metadata()?.len();
        Ok((f, n))
    })
    .await?;
    let source = ReaderStream::with_capacity(tokio::fs::File::from_std(file), 128 * 1024);
    let stream = stream::unfold((source, guard), |(mut source, guard)| async move {
        source.next().await.map(|chunk| (chunk, (source, guard)))
    });
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_LENGTH, size.to_string()),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}
fn workspace(h: &HeaderMap) -> Http<Option<String>> {
    h.contains_key("x-chrono-folder")
        .then(|| path(h, "x-chrono-folder"))
        .transpose()
}

pub async fn absent(State(s): State<Shared>, h: HeaderMap) -> Http<Status> {
    let lib = resolve(&s, &h).await?;
    let path = path(&h, "x-chrono-path")?;
    let folder = workspace(&h)?;
    let guard = permit(&s.scans)?;
    worker(Status::CONFLICT, move || {
        let _guard = guard;
        storage::require_absent(&lib, &path, folder.as_deref())
    })
    .await?;
    Ok(Status::NO_CONTENT)
}

pub async fn remove(State(s): State<Shared>, h: HeaderMap) -> Http<Status> {
    let lib = resolve(&s, &h).await?;
    let device = token(&h)?;
    let path = path(&h, "x-chrono-path")?;
    let folder = workspace(&h)?;
    let hash = if !h.contains_key(header::IF_NONE_MATCH)
        && header(&h, "if-match").ok() == Some("\"folder\"")
    {
        "folder".to_string()
    } else {
        previous(&h)?.ok_or(Status::PRECONDITION_REQUIRED)?
    };
    let guard = permit(&s.transfers)?;
    let removed = worker(Status::CONFLICT, move || {
        let _guard = guard;
        storage::remove_item(&lib, &path, folder.as_deref(), &hash, || {
            ensure!(
                Arc::ptr_eq(&lib, &account::authorized(&s, &device)?),
                "revoked"
            );
            Ok(())
        })
    })
    .await?;
    Ok(if removed {
        Status::NO_CONTENT
    } else {
        Status::OK
    })
}

pub async fn upload(State(s): State<Shared>, h: HeaderMap, body: Body) -> Http<Status> {
    let lib = resolve(&s, &h).await?;
    let device = token(&h)?;
    let plan = storage::Plan {
        folder: workspace(&h)?,
        path: path(&h, "x-chrono-path")?,
        previous: previous(&h)?,
        hash: header(&h, "x-chrono-sha256")?.to_owned(),
        size: header(&h, "x-chrono-size")?
            .parse()
            .map_err(|_| Status::BAD_REQUEST)?,
        time: header(&h, "x-chrono-mtime")?
            .parse()
            .map_err(|_| Status::BAD_REQUEST)?,
    };
    if plan.size > LIMIT {
        return Err(Status::PAYLOAD_TOO_LARGE);
    }
    if h.contains_key(header::CONTENT_LENGTH)
        && header(&h, "content-length")?.parse::<u64>() != Ok(plan.size)
    {
        return Err(Status::BAD_REQUEST);
    }
    plan.validate().map_err(|_| Status::BAD_REQUEST)?;
    let guard = permit(&s.transfers)?;
    // Backpressure bounds queued data. Only an explicit EOF after a complete body can commit.
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Option<axum::body::Bytes>>(4);
    let task = tokio::task::spawn_blocking(move || -> Result<()> {
        let _guard = guard;
        let mut stage = storage::Stage::create(&lib, plan)?;
        while let Some(chunk) = rx.blocking_recv().context("disconnected")? {
            stage.push(&chunk)?;
        }
        ensure!(
            Arc::ptr_eq(&lib, &account::authorized(&s, &device)?),
            "revoked"
        );
        stage.commit(&lib)
    });
    let mut input = body.into_data_stream();
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(90), input.next())
        .await
        .map_err(|_| Status::REQUEST_TIMEOUT)?
    {
        let data = chunk.map_err(|_| Status::BAD_REQUEST)?;
        tx.send(Some(data)).await.map_err(|_| Status::CONFLICT)?;
    }
    tx.send(None).await.map_err(|_| Status::CONFLICT)?;
    task.await
        .map_err(|_| Status::INTERNAL_SERVER_ERROR)?
        .map_err(|_| Status::CONFLICT)?;
    Ok(Status::NO_CONTENT)
}
