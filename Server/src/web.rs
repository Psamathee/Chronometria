use super::*;
use axum::{
    Form,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode as Status, header},
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use std::fmt::Write as _;

const COOKIE: &str = "__Host-chrono";

pub async fn headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    for (k, v) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        (
            "content-security-policy",
            "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
        ),
    ] {
        res.headers_mut().insert(k, HeaderValue::from_static(v));
    }
    res
}

fn session(headers: &HeaderMap) -> String {
    headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .filter_map(|s| s.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v.to_owned())
        .unwrap_or_default()
}
fn csrf(session: &str) -> String {
    digest(format!("form/{session}"))
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn page(content: String) -> Response {
    Html(include_str!("admin.html").replace("{{body}}", &content)).into_response()
}
fn message(status: Status, text: &str) -> Response {
    (
        status,
        page(format!(
            "<h1>操作未完成</h1><p>{text}</p><a href=\"/\">返回管理页</a>"
        )),
    )
        .into_response()
}
fn redirect(token: &str) -> Response {
    let mut out = Redirect::to("/").into_response();
    let ttl = if token.is_empty() { 0 } else { 1800 };
    out.headers_mut().insert(
        header::SET_COOKIE,
        format!("{COOKIE}={token}; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age={ttl}")
            .parse()
            .unwrap(),
    );
    out
}

fn render(server: &Server, session: &str, issued: Option<(&str, &str)>) -> Result<Response> {
    let db = server.db()?;
    if !account::session_ok(&db, session)? {
        let setup = !account::configured(&db)?;
        let (title, extra, action, autocomplete) = if setup {
            (
                "创建管理员",
                r#"<p>从 NAS 的 data/Setup.txt 复制初始化码。完成注册后入口自动关闭。</p>
            <label>初始化码<input type=password name=setup autocomplete=off required></label>"#,
                "setup",
                "new-password",
            )
        } else {
            ("管理员登录", "", "login", "current-password")
        };
        return Ok(page(format!(
            r#"<h1>{title}</h1><form method=post action="/">{extra}
        <label>管理员账号<input name=user autocomplete=username required maxlength=128></label>
        <label>密码 · 至少 14 个字符<input name=password type=password autocomplete={autocomplete} minlength=14 required></label>
        <button name=action value={action}>{title}</button></form>"#
        )));
    }
    let field = format!("<input type=hidden name=csrf value=\"{}\">", csrf(session));
    let mut html = format!(
        r#"<header><h1>项目库</h1><form method=post>{field}<button class=quiet name=action value=logout>退出登录</button></form></header>"#
    );
    if let Some((name, code)) = issued {
        write!(
            html,
            r#"<section><strong>{} · 一次性配对码</strong><code>{}</code>
            <p>请在 10 分钟内粘贴到 Mac 时录。使用一次即失效，请勿转发。</p></section>"#,
            escape(name),
            escape(code)
        )?;
    }
    html.push_str("<p>为要连接的库生成配对码。生成新码后，该库尚未使用的旧码立即失效。</p>");
    for (id, book) in &server.books {
        write!(
            html,
            r#"<form method=post class=row>{field}<input type=hidden name=id value="{id}"><b>{}</b>
            <button name=action value=issue>生成配对码</button></form>"#,
            escape(&book.name)
        )?;
    }
    html.push_str("<h2>已授权设备</h2><p>撤销后，设备下次访问该库时须重新配对。</p>");
    let mut stmt=db.prepare("SELECT d.id,d.name,b.name,datetime(d.created,'unixepoch') FROM devices d JOIN books b ON b.id=d.book ORDER BY d.created DESC")?;
    let mut rows = stmt.query([])?;
    let mut count = 0;
    while let Some(r) = rows.next()? {
        count += 1;
        let (id, name, book, date): (String, String, String, String) =
            (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
        write!(
            html,
            r#"<form method=post class=row>{field}<input type=hidden name=id value="{}">
            <div><b>{}</b><small>{} · {} UTC</small></div><button class=quiet name=action value=revoke>撤销授权</button></form>"#,
            escape(&id),
            escape(&name),
            escape(&book),
            escape(&date)
        )?;
    }
    if count == 0 {
        html.push_str("<small>还没有配对设备</small>");
    }
    Ok(page(html))
}

pub async fn home(State(s): State<Shared>, h: HeaderMap) -> Response {
    tokio::task::spawn_blocking(move || render(&s, &session(&h), None))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| message(Status::INTERNAL_SERVER_ERROR, "无法读取管理数据"))
}

#[derive(Deserialize)]
pub struct Fields {
    action: String,
    user: Option<String>,
    password: Option<String>,
    setup: Option<String>,
    id: Option<String>,
    csrf: Option<String>,
}

pub async fn submit(State(s): State<Shared>, h: HeaderMap, Form(f): Form<Fields>) -> Response {
    let sess = session(&h);
    let is_login = matches!(f.action.as_str(), "login" | "setup");
    let permit = if is_login {
        if s.limited(0) {
            return message(Status::TOO_MANY_REQUESTS, "尝试过多，请稍后再试");
        }
        let Ok(lock) = s.passwords.clone().try_acquire_owned() else {
            return message(Status::TOO_MANY_REQUESTS, "正在验证登录，请稍后再试");
        };
        Some(lock)
    } else {
        None
    };
    tokio::task::spawn_blocking(move || -> Result<Response> {
        let _guard = permit;
        if is_login {
            ensure!((f.action == "setup") == f.setup.is_some(), "form mismatch");
            let token = account::login(
                &s,
                &f.user.context("user")?,
                &f.password.context("password")?,
                f.setup.as_deref(),
            )?;
            return Ok(redirect(&token));
        }
        let db = s.db()?;
        ensure!(
            account::session_ok(&db, &sess)? && f.csrf == Some(csrf(&sess)),
            "unauthorized"
        );
        match f.action.as_str() {
            "issue" => {
                let id = f.id.context("id")?;
                let code = account::invite(&s, &id)?;
                render(&s, &sess, Some((&s.books[&id].name, &code)))
            }
            "revoke" => {
                db.execute("DELETE FROM devices WHERE id=?", [f.id.context("id")?])?;
                Ok(Redirect::to("/").into_response())
            }
            "logout" => {
                db.execute("DELETE FROM sessions WHERE hash=?", [digest(sess)])?;
                Ok(redirect(""))
            }
            _ => anyhow::bail!("bad action"),
        }
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or_else(|| message(Status::FORBIDDEN, "请检查输入或重新登录。"))
}
