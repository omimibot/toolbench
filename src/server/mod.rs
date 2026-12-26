pub mod assets;
mod json;
mod middleware;
pub(crate) mod range;
mod response;
mod routes;
pub(crate) mod shutdown;
use crate::{
    memory::{CleanRequest, Manager},
    platform,
};
use futures_util::FutureExt;
use hyper::{body::Incoming, server::conn::http1, service::service_fn, Method, Request};
use hyper_util::rt::TokioIo;
use response::*;
use std::{convert::Infallible, io, panic::AssertUnwindSafe, sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    sync::{watch, Semaphore},
    task::{spawn_blocking, JoinSet},
    time::Instant,
};

struct App {
    renamer: Arc<std::sync::Mutex<crate::tools::Renamer>>,
    share: crate::lanshare::Manager,
    studio: Arc<Semaphore>,
    vault: Arc<std::sync::Mutex<crate::vault::Manager>>,
    media: Arc<crate::media::Manager>,
    link_slots: Semaphore,
    host: String,
    token: String,
    manager: Arc<Manager>,
    slots: Arc<Semaphore>,
}
fn internal() -> Reply {
    fail(500, "internal server error")
}
impl App {
    async fn handle(&self, mut req: Request<Incoming>, deadline: Instant) -> Reply {
        if let Some(r) = middleware::reject(&req, &self.host, &self.token) {
            return r;
        }
        let path = req.uri().path();
        // Keep the largest route future out of every Hyper connection.
        // Exact power routes (including converters) precede the studio prefix.
        if let Some(route) = crate::tools::route(path) {
            return Box::pin(self.power(req, deadline, route)).await;
        }
        if path.starts_with("/api/share/") {
            return Box::pin(self.share(req, deadline)).await;
        }
        if path.starts_with("/api/convert/") || path.starts_with("/api/pin/") {
            return Box::pin(self.studio(req, deadline)).await;
        }
        if path.starts_with("/api/vault/") || path.starts_with("/api/links/") {
            return Box::pin(self.handle_vault_or_links(req, deadline)).await;
        }
        let get = matches!(*req.method(), Method::GET | Method::HEAD);
        let asset = assets::WEB.iter().find(|a| a.route == path);
        let clean = path == "/api/memory/clean";
        let post = clean || path == "/api/memory/policy";
        if asset.is_none()
            && !post
            && !matches!(path, "/api/system" | "/api/ports" | "/api/memory/status")
        {
            return missing();
        }
        let allowed = if post {
            req.method() == Method::POST
        } else {
            get
        };
        if !allowed {
            let mut r = send(405, "text/plain; charset=utf-8", "Method Not Allowed\n");
            r.headers_mut().insert(
                "allow",
                hyper::header::HeaderValue::from_static(if post { "POST" } else { "GET, HEAD" }),
            );
            return r;
        }
        if let Some(a) = asset {
            if path == "/" && req.method() == Method::GET {
                return send(200, a.mime, a.body.replace("__TOKEN__", &self.token));
            }
            return send(200, a.mime, if path == "/" { "" } else { a.body });
        }
        let mgr = self.manager.clone();
        if get {
            let path = path.to_owned();
            return spawn_blocking(move || {
                json(
                    200,
                    match path.as_str() {
                        "/api/system" => platform::system(),
                        "/api/ports" => platform::ports(),
                        _ => mgr.status(),
                    },
                )
            })
            .await
            .unwrap_or_else(|_| internal());
        }
        let permit = if clean {
            let Ok(p) = self.slots.clone().try_acquire_owned() else {
                return fail(429, "busy");
            };
            Some(p)
        } else {
            None
        };
        let body = match json::read(&mut req, deadline).await {
            Ok(v) => v,
            Err(r) => return r,
        };
        spawn_blocking(move || {
            let _permit = permit;
            if clean {
                let Ok(r) = serde_json::from_value::<CleanRequest>(body) else {
                    return fail(400, json::INVALID);
                };
                if let Err(e) = r.validate() {
                    return fail(400, &e);
                }
                let result = mgr.clean("manual", r);
                json(
                    200,
                    serde_json::json!({"result":result,"status":mgr.status()}),
                )
            } else {
                match mgr.update(body) {
                    Ok(()) => json(200, mgr.status()),
                    Err(e) => fail(400, &e),
                }
            }
        })
        .await
        .unwrap_or_else(|_| internal())
    }
}
pub async fn serve(addr: &str, manager: Manager, ready: impl FnOnce(&str)) -> io::Result<()> {
    let port = addr
        .strip_prefix("127.0.0.1:")
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| io::Error::other("use 127.0.0.1:port"))?;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let host = listener.local_addr()?.to_string();
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|e| io::Error::other(e.to_string()))?;
    let token = key.iter().map(|b| format!("{b:02x}")).collect();
    let manager = Arc::new(manager);
    let path = crate::config::policy_path()
        .ok_or_else(|| io::Error::other("vault unavailable"))?
        .with_file_name("vault")
        .join("vault.json");
    let vault = Arc::new(std::sync::Mutex::new(crate::vault::Manager::new(path)?));
    let media = crate::media::Manager::new(
        std::env::home_dir()
            .map(|p| p.join("Downloads/Toolbench"))
            .unwrap_or_default(),
    );
    let (stop, rx) = watch::channel(false);
    let expiry = tokio::spawn({
        let mut shutdown = rx.clone();
        let vault = vault.clone();
        async move {
            loop {
                tokio::select! {
                    _ = shutdown.changed() => break,
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                }
                if let Ok(mut v) = vault.try_lock() {
                    v.expire()
                }
            }
        }
    });
    let monitor = tokio::spawn(manager.clone().monitor_until(rx.clone()));
    let app = Arc::new(App {
        renamer: Default::default(),
        share: Default::default(),
        studio: Arc::new(Semaphore::new(1)),
        vault,
        media,
        link_slots: Semaphore::new(4),
        host,
        token,
        manager,
        slots: Arc::new(Semaphore::new(4)),
    });
    let mut tasks = JoinSet::new();
    ready(&format!("http://{}", app.host));
    let signal = shutdown::signal();
    tokio::pin!(signal);
    let outcome = loop {
        let accepted = tokio::select! {
            _ = &mut signal => break Ok(()),
            _ = tasks.join_next(), if !tasks.is_empty() => continue,
            accepted = listener.accept() => accepted,
        };
        let (stream, _) = match accepted {
            Ok(conn) => conn,
            Err(e) => break Err(e),
        };
        tasks.spawn(connection(stream, app.clone(), rx.clone()));
    };
    drop(listener);
    let _ = stop.send(true);
    app.share.stop(true).await;
    app.media.close().await;
    app.vault.lock().unwrap_or_else(|e| e.into_inner()).close();
    let _ = expiry.await;
    let _ = monitor.await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while tasks.join_next().await.is_some() {}
    })
    .await
    .map_err(io::Error::other)?;
    outcome
}

async fn connection(stream: tokio::net::TcpStream, app: Arc<App>, mut stop: watch::Receiver<bool>) {
    let (io, clock) = shutdown::Timed::new(stream);
    let service = service_fn(move |req| {
        let app = app.clone();
        let clock = clock.clone();
        async move {
            let deadline = clock.begin_body();
            let reply = AssertUnwindSafe(app.handle(req, deadline))
                .catch_unwind()
                .await
                .unwrap_or_else(|_| internal());
            clock.idle();
            Ok::<_, Infallible>(middleware::secure(reply))
        }
    });
    let conn = http1::Builder::new()
        .header_read_timeout(None)
        .serve_connection(TokioIo::new(io), service);
    tokio::pin!(conn);
    tokio::select! {
        _ = &mut conn => {},
        _ = stop.changed() => {
            conn.as_mut().graceful_shutdown();
            let _ = conn.await;
        }
    }
}

#[test]
fn server_futures_stay_small() {
    // Infer the opaque future types without constructing a live Hyper body or socket.
    fn check<A, B, C, F: std::future::Future>(name: &str, _: impl FnOnce(A, B, C) -> F) {
        let bytes = size_of::<F>();
        assert!(bytes <= 16 * 1024, "{name} future is {bytes} bytes");
    }
    check("request", App::handle);
    check("connection", connection);
}
