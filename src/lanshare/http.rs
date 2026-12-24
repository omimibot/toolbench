use super::*;
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Full, Limited, StreamBody};
use hyper::{
    body::{Bytes, Frame, Incoming},
    server::conn::http1,
    service::service_fn,
    Method, Request, Response,
};
use hyper_util::rt::TokioIo;
use std::{
    convert::Infallible,
    io::{self, Read, Seek, SeekFrom, Write},
};
use subtle::ConstantTimeEq;
use tokio::{sync::mpsc, task::JoinSet};

type Reply = Response<UnsyncBoxBody<Bytes, io::Error>>;
fn send(code: u16, mime: &str, data: impl Into<Bytes>) -> Reply {
    Response::builder()
        .status(code)
        .header("Content-Type", mime)
        .body(
            Full::new(data.into())
                .map_err(|never| match never {})
                .boxed_unsync(),
        )
        .expect("internal status and content type are valid")
}
fn empty(code: u16) -> Reply {
    send(code, "text/plain; charset=utf-8", "")
}
fn reply(v: Value) -> Reply {
    send(200, "application/json", format!("{v}\n"))
}

pub async fn serve(listener: TcpListener, s: Arc<Session>, ttl: Duration) {
    let mut tasks = JoinSet::new();
    if s.discover {
        tasks.spawn(discovery::discover(s.clone()));
    }
    let end = tokio::time::sleep(ttl);
    tokio::pin!(end);
    loop {
        tokio::select! {
            _ = &mut end => break,
            _ = s.stop.cancelled() => break,
            _ = tasks.join_next(), if !tasks.is_empty() => {},
            accepted = listener.accept() => {
                let Ok((stream,addr))=accepted else {break};
                tasks.spawn(connection(stream,addr.ip(),s.clone()));
            }
        }
    }
    drop(listener);
    tasks.shutdown().await
}

async fn connection(stream: tokio::net::TcpStream, ip: std::net::IpAddr, s: Arc<Session>) {
    let (io, clock) =
        crate::server::shutdown::Timed::with_idle_limit(stream, Duration::from_secs(30));
    let service = service_fn(move |req| {
        let s = s.clone();
        let clock = clock.clone();
        async move {
            clock.begin_body();
            let mut r = route(s, req, ip.to_string()).await;
            clock.idle();
            const CSP:&str="default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";
            for (k, v) in [
                ("cache-control", "no-store"),
                ("referrer-policy", "no-referrer"),
                ("x-content-type-options", "nosniff"),
                ("content-security-policy", CSP),
            ] {
                r.headers_mut()
                    .insert(k, hyper::header::HeaderValue::from_static(v));
            }
            Ok::<_, Infallible>(r)
        }
    });
    let _ = http1::Builder::new()
        .header_read_timeout(None)
        .max_buf_size(16384)
        .serve_connection(TokioIo::new(io), service)
        .await;
}
async fn route(s: Arc<Session>, req: Request<Incoming>, ip: String) -> Reply {
    let (h, body) = req.into_parts();
    let hdr = |key: &str| {
        h.headers
            .get(key)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    let host = hdr("host");
    let origin = format!("http://{host}");
    let post = h.method == Method::POST;
    let head = h.method == Method::HEAD;
    let get = h.method == Method::GET || head;
    if h.headers.get_all("host").iter().count() != 1
        || h.uri.authority().is_some_and(|a| a.as_str() != host)
        || !s.urls.contains(&origin)
        || h.headers.get_all("origin").iter().count() > 1
        || (post || h.headers.contains_key("origin")) && hdr("origin") != origin
    {
        return empty(403);
    }
    if s.stop.is_cancelled() || SystemTime::now() >= s.expires {
        return empty(410);
    }
    let path = h.uri.path();
    if path.contains(['%', '\\'])
        || path != "/"
            && path
                .split('/')
                .skip(1)
                .any(|p| matches!(p, "" | "." | ".."))
    {
        return empty(404);
    }
    match path {
        "/" if get => {
            return send(
                200,
                "text/html; charset=utf-8",
                include_bytes!("../../assets/lanshare/index.html").as_slice(),
            )
        }
        "/client.js" if get => {
            return send(
                200,
                "text/javascript; charset=utf-8",
                include_bytes!("../../assets/lanshare/client.js").as_slice(),
            )
        }
        "/client.css" if get => {
            return send(
                200,
                "text/css; charset=utf-8",
                include_bytes!("../../assets/lanshare/client.css").as_slice(),
            )
        }
        "/pair" if post => return pair(&s, body, ip).await,
        "/files" if get => {}
        "/upload" if post => {}
        _ if get && path.starts_with("/files/") && !path[7..].contains('/') => {}
        "/" | "/client.js" | "/client.css" | "/pair" | "/files" | "/upload" => return empty(405),
        _ => return send(404, "text/plain; charset=utf-8", "404 page not found\n"),
    }
    let mut token = hdr("x-share-token");
    if token.is_empty()
        && path.starts_with("/files/")
        && matches!(hdr("sec-fetch-site"), "" | "same-origin")
    {
        let prefix = format!("share_{}=", s.id);
        token = hdr("cookie")
            .split(';')
            .find_map(|c| c.trim().strip_prefix(&prefix))
            .unwrap_or("")
    }
    if token.len() != 64 || !s.state().tokens.contains(&s.key(token)) {
        return empty(401);
    }
    match path {
        "/files" => {
            reply(json!({"files":s.state().files(),"allow_upload":s.allow,"max_upload_mb":s.limit}))
        }
        "/upload" => upload(&s, ip, &h.headers, body).await,
        _ => download(s, ip, &path[7..], head, &h.headers).await,
    }
}
async fn pair(s: &Session, body: Incoming, ip: String) -> Reply {
    let pin = tokio::time::timeout(Duration::from_secs(5), Limited::new(body, 256).collect())
        .await
        .ok()
        .and_then(|r| r.ok())
        .and_then(|v| serde_json::from_slice::<Value>(&v.to_bytes()).ok())
        .and_then(|v| {
            v.as_object()?
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("pin"))?
                .1
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_default();
    let mut st = s.state();
    if s.stop.is_cancelled()
        || st
            .pin_expiry
            .is_none_or(|expiry| SystemTime::now() >= expiry)
    {
        return empty(410);
    }
    st.bad.retain(|_, a| {
        a.retain(|t| t.elapsed() < Duration::from_secs(60));
        !a.is_empty()
    });
    if st.failures >= 20 || st.bad.get(&ip).is_some_and(|a| a.len() >= 5) || st.tokens.len() >= 512
    {
        return empty(429);
    }
    if !bool::from(st.pin.as_bytes().ct_eq(pin.as_bytes())) {
        st.failures += 1;
        st.bad.entry(ip).or_default().push(Instant::now());
        return empty(401);
    }
    let Ok(token) = random(32) else {
        return empty(500);
    };
    st.tokens.insert(s.key(&token));
    let mut r = reply(json!({"token":token}));
    r.headers_mut().insert(
        "set-cookie",
        format!(
            "share_{}={token}; Path=/files/; Expires={}; HttpOnly; SameSite=Strict",
            s.id,
            httpdate::fmt_http_date(s.expires)
        )
        .parse()
        .expect("hex session identifiers and ASCII HTTP date"),
    );
    r
}
fn transfer(direction: &str, ip: &str, name: &str) -> Value {
    json!({"Time":timestamp(SystemTime::now()),"Direction":direction,"IP":ip,"Name":name,"Bytes":0,"Status":"failed"})
}
async fn upload(s: &Session, ip: String, h: &hyper::HeaderMap, body: Incoming) -> Reply {
    if !s.allow {
        return empty(403);
    }
    let Ok(_permit) = s.uploads.try_acquire() else {
        return empty(429);
    };
    let Some(name) = filename(h) else {
        return empty(400);
    };
    let mut t = transfer("receive", &ip, &name);
    let dir = s.state().history.inbox.clone();
    let mut n = 0;
    let result = files::save(&dir, body, s.limit << 20, &mut n).await;
    t["Bytes"] = n.into();
    let status = match result {
        Ok(path) if !s.stop.is_cancelled() && SystemTime::now() < s.expires => {
            if let Ok(p) = path.keep() {
                let id = p
                    .file_name()
                    .expect("persisted temporary file has a generated name")
                    .to_string_lossy();
                let f = json!({"ID":id,"Name":name,"Folder":false,"Bytes":n});
                s.state().history.received.push(f);
                t["Status"] = "complete".into();
                201
            } else {
                400
            }
        }
        Ok(_) => 410,
        Err(code) => code,
    };
    s.record(t);
    empty(status)
}
struct Sink(mpsc::Sender<io::Result<Bytes>>);
impl Write for Sink {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let n = b.len().min(65536);
        if n > 0 {
            self.0
                .blocking_send(Ok(Bytes::copy_from_slice(&b[..n])))
                .map_err(|_| io::ErrorKind::BrokenPipe)?
        }
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
struct Download {
    _permit: tokio::sync::OwnedSemaphorePermit,
    session: Arc<Session>,
    log: Value,
    n: u64,
}
impl Drop for Download {
    fn drop(&mut self) {
        self.log["Bytes"] = self.n.into();
        self.session.record(self.log.take())
    }
}
fn disposition(name: &str) -> String {
    let fallback: String = name
        .chars()
        .map(|c| if c.is_ascii() && c != '%' { c } else { '_' })
        .collect();
    let mut value = format!("attachment; filename=\"{fallback}\"");
    if name != fallback {
        value.push_str("; filename*=UTF-8''");
        value.extend(percent_encoding::utf8_percent_encode(
            name,
            percent_encoding::NON_ALPHANUMERIC,
        ));
    }
    value
}
async fn download(
    s: Arc<Session>,
    ip: String,
    id: &str,
    head: bool,
    h: &hyper::HeaderMap,
) -> Reply {
    let Ok(permit) = s.downloads.clone().try_acquire_owned() else {
        return empty(429);
    };
    let item = s.state().files.iter().find(|v| v.info["ID"] == id).cloned();
    let Some(item) = item else { return empty(404) };
    let Some(name) = item.info["Name"].as_str() else {
        return empty(500);
    };
    let mut name = name.to_owned();
    if item.folder {
        name += ".zip"
    }
    let mut guard = Download {
        _permit: permit,
        session: s,
        log: transfer("send", &ip, &name),
        n: 0,
    };
    let mut r = empty(200);
    let mut source = None;
    if !item.folder {
        let copy = item.clone();
        let stop = guard.session.stop.child_token();
        let _cancel = stop.clone().drop_guard();
        let Ok(Ok((file, digest))) = spawn_blocking(move || copy.download(&stop)).await else {
            return empty(410);
        };
        let Some(e) = item.entries.first() else {
            return empty(410);
        };
        let etag = format!("\"{digest}\"");
        let range = crate::server::range::select(h, e.size, e.modified, &etag, head);
        r = empty(range.status);
        r.headers_mut().extend(range.headers);
        let (Ok(tag), Ok(hash)) = (etag.parse(), digest.parse()) else {
            return empty(500);
        };
        r.headers_mut().insert("etag", tag);
        r.headers_mut().insert("x-content-sha256", hash);
        if range.status == 206 {
            guard.log["Offset"] = range.offset.into();
            guard.log["Total"] = e.size.into();
        }
        source = Some((file, range.offset, range.length))
    }
    let disposition = disposition(&name);
    let Ok(disposition) = disposition.parse() else {
        return empty(400);
    };
    r.headers_mut().insert("content-disposition", disposition);
    r.headers_mut().insert(
        "content-type",
        if item.folder {
            "application/zip"
        } else {
            "application/octet-stream"
        }
        .parse()
        .expect("static download MIME type"),
    );
    if r.status().is_client_error() {
        return r;
    }
    let expected = source.as_ref().map(|v| v.2);
    if head || r.status() == 304 || expected == Some(0) {
        guard.log["Status"] = "complete".into();
        return r;
    }
    let (tx, rx) = mpsc::channel(4);
    spawn_blocking(move || {
        let mut sink = Sink(tx);
        let result = if let Some((mut file, offset, n)) = source {
            file.seek(SeekFrom::Start(offset))
                .and_then(|_| io::copy(&mut file.take(n), &mut sink))
                .and_then(|len| {
                    if len == n {
                        Ok(())
                    } else {
                        Err(io::ErrorKind::UnexpectedEof.into())
                    }
                })
        } else {
            item.archive(&mut sink)
        };
        if let Err(e) = result {
            let _ = sink.0.blocking_send(Err(e));
        }
    });
    let stream = futures_util::stream::unfold((rx, guard), move |(mut rx, mut guard)| async move {
        match rx.recv().await {
            Some(Ok(bytes)) => {
                guard.n += bytes.len() as u64;
                if expected == Some(guard.n) {
                    guard.log["Status"] = "complete".into()
                }
                Some((Ok(Frame::data(bytes)), (rx, guard)))
            }
            Some(Err(e)) => Some((Err(e), (rx, guard))),
            None => {
                if expected.is_none() {
                    guard.log["Status"] = "complete".into()
                }
                None
            }
        }
    });
    *r.body_mut() = StreamBody::new(stream).boxed_unsync();
    r
}
