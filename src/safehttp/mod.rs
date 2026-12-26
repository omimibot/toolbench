//! Validate the original authority before URL normalization, then dial only
//! the approved address. No proxy, connection pool or implicit redirects.
use http_body_util::{BodyExt, Full};
use hyper::{
    body::{Bytes, Incoming},
    client::conn::http1,
    Request, Response,
};
use rustls::{pki_types::ServerName, ClientConfig, RootCertStore};
use std::{
    net::{IpAddr, SocketAddr},
    sync::LazyLock,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt},
    net::{lookup_host, TcpStream},
    time::timeout,
};
use url::Url;
pub const INVALID: &str = "expected a public HTTP(S) URL on port 80 or 443";
const FAILED: &str = "invalid or unavailable URL";
type Result<T> = std::result::Result<T, &'static str>;
static SPECIAL: LazyLock<Vec<ipnet::IpNet>> = LazyLock::new(|| {
    "0.0.0.0/8 100.64.0.0/10 192.0.0.0/24 192.0.2.0/24 192.88.99.0/24 198.18.0.0/15 198.51.100.0/24 203.0.113.0/24 240.0.0.0/4 2001::/23 2001:db8::/32 2002::/16 3fff::/20".split_whitespace().map(|s|s.parse().expect("valid reserved CIDR")).collect()
});
pub fn public(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    !ip.is_loopback()
        && !ip.is_multicast()
        && !SPECIAL.iter().any(|p| p.contains(&ip))
        && match ip {
            IpAddr::V4(v) => !v.is_private() && !v.is_link_local(),
            IpAddr::V6(v) => v.segments()[0] >> 13 == 1,
        }
}
fn authority(raw: &str) -> Result<&str> {
    raw.split_once("://")
        .filter(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        })
        .map(|(_, s)| s.split(['/', '?', '#']).next().unwrap_or_default())
        .ok_or(INVALID)
}
fn syntax(raw: &str, local: bool) -> Result<(Url, Option<IpAddr>)> {
    if raw.len() > 16384 || raw.contains([' ', '\\']) || raw.chars().any(char::is_control) {
        return Err(INVALID);
    }
    let auth = authority(raw)?;
    // Go rejects malformed escapes in paths and fragments, but retains raw queries.
    let (base, fragment) = raw.split_once('#').unwrap_or((raw, ""));
    let path = base.split('?').next().unwrap_or_default();
    for part in [path, fragment] {
        if part.split('%').skip(1).any(|s| {
            !s.as_bytes()
                .get(..2)
                .is_some_and(|v| v.iter().all(u8::is_ascii_hexdigit))
        }) {
            return Err(INVALID);
        }
    }
    if auth.is_empty() || auth.contains(['@', '%']) || auth.ends_with(':') {
        return Err(INVALID);
    }
    let u = Url::parse(raw).map_err(|_| INVALID)?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(INVALID);
    }
    let (h, port) = if auth.ends_with(']') {
        (auth, "")
    } else {
        auth.rsplit_once(':').unwrap_or((auth, ""))
    };
    if local && u.port() != Some(0) {
        match h.to_ascii_lowercase().as_str() {
            "localhost" | "127.0.0.1" => {
                return Ok((u, Some(std::net::Ipv4Addr::LOCALHOST.into())))
            }
            "[::1]" => return Ok((u, Some(std::net::Ipv6Addr::LOCALHOST.into()))),
            _ => (),
        }
    }
    if !matches!(port, "" | "80" | "443") {
        return Err(INVALID);
    }
    let host = h
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(h);
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !public(ip) || ip.is_ipv6() != h.starts_with('[') {
            return Err(INVALID);
        }
        return Ok((u, Some(ip.to_canonical())));
    }
    let domain = h.strip_suffix('.').unwrap_or(h);
    let last = domain
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if h.len() > 253
        || last == "localhost"
        || last.bytes().all(|b| b.is_ascii_digit())
        || last
            .strip_prefix("0x")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit()))
        || domain.split('.').any(|s| {
            s.is_empty()
                || s.len() > 63
                || s.starts_with('-')
                || s.ends_with('-')
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(INVALID);
    }
    Ok((u, None))
}
pub fn parse(raw: &str) -> Result<Url> {
    syntax(raw, false).map(|v| v.0)
}
fn pin(ips: impl Iterator<Item = SocketAddr>) -> Result<SocketAddr> {
    let mut first = None;
    for addr in ips {
        if !public(addr.ip()) || matches!(addr,SocketAddr::V6(v) if v.scope_id()!=0) {
            return Err(INVALID);
        }
        first.get_or_insert(SocketAddr::new(addr.ip().to_canonical(), addr.port()));
    }
    first.ok_or(INVALID)
}
async fn resolve(raw: &str, local: bool) -> Result<(Url, SocketAddr)> {
    let (u, ip) = syntax(raw, local)?;
    let port = u.port_or_known_default().ok_or(INVALID)?;
    let addr = if let Some(ip) = ip {
        SocketAddr::new(ip, port)
    } else {
        let ips = timeout(
            Duration::from_secs(3),
            lookup_host((u.host_str().ok_or(INVALID)?, port)),
        )
        .await
        .map_err(|_| INVALID)?
        .map_err(|_| INVALID)?;
        pin(ips)?
    };
    Ok((u, addr))
}
pub async fn validate(raw: &str) -> Result<()> {
    resolve(raw, false).await.map(|_| ())
}
async fn send<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    stream: S,
    req: Request<Full<Bytes>>,
) -> Result<Response<Incoming>> {
    let (mut tx, conn) = http1::Builder::new()
        .max_buf_size(32768)
        .handshake(hyper_util::rt::TokioIo::new(stream))
        .await
        .map_err(|_| FAILED)?;
    tokio::spawn(async move {
        let _ = conn.await;
    });
    tx.send_request(req).await.map_err(|_| FAILED)
}
pub async fn round_trip(
    raw: &str,
    mut req: Request<Full<Bytes>>,
    allow_loopback: bool,
) -> Result<Response<Incoming>> {
    let (u, addr) = resolve(raw, allow_loopback).await?;
    let host = authority(raw)?;
    if req.headers().get_all("host").iter().count() > 1
        || req
            .headers()
            .get("host")
            .is_some_and(|h| !h.as_bytes().eq_ignore_ascii_case(host.as_bytes()))
    {
        return Err(INVALID);
    }
    req.headers_mut()
        .insert("host", host.parse().map_err(|_| INVALID)?);
    req.headers_mut().insert(
        "connection",
        hyper::header::HeaderValue::from_static("close"),
    );
    *req.uri_mut() = u[url::Position::BeforePath..url::Position::AfterQuery]
        .parse()
        .map_err(|_| INVALID)?;
    let stream = timeout(Duration::from_secs(3), TcpStream::connect(addr))
        .await
        .map_err(|_| FAILED)?
        .map_err(|_| FAILED)?;
    if u.scheme() == "http" {
        return send(stream, req).await;
    }
    let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    #[allow(deprecated)]
    let cfg = ClientConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
        .with_safe_default_protocol_versions()
        .map_err(|_| FAILED)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from(
        u.host_str()
            .ok_or(INVALID)?
            .trim_matches(['[', ']'])
            .to_owned(),
    )
    .map_err(|_| INVALID)?;
    let tls = tokio_rustls::TlsConnector::from(std::sync::Arc::new(cfg))
        .connect(name, stream)
        .await
        .map_err(|_| FAILED)?;
    send(Box::new(tls), req).await
}
#[derive(serde::Serialize)]
pub struct Metadata {
    pub final_url: String,
    pub redirects: Vec<String>,
    pub status: u16,
    pub content_type: String,
}
fn redirect(raw: &str, loc: &str) -> Result<String> {
    if loc.len() > 16384
        || loc.is_empty()
        || loc.contains([' ', '\\'])
        || loc.chars().any(char::is_control)
    {
        return Err(INVALID);
    }
    let base = parse(raw)?;
    let next = if loc.starts_with("//") {
        format!("{}:{loc}", base.scheme())
    } else if Url::parse(loc).is_ok() {
        loc.into()
    } else {
        base.join(loc).map_err(|_| INVALID)?.into()
    };
    parse(&next)?;
    Ok(next)
}
pub async fn fetch<W: AsyncWrite + Unpin>(
    raw: &str,
    mut limit: usize,
    open: impl FnOnce(&Metadata) -> Result<W>,
) -> Result<(Metadata, W)> {
    if !(1..=1 << 30).contains(&limit) {
        return Err("invalid byte limit");
    }
    timeout(Duration::from_secs(10), async {
        let mut raw = raw.to_owned();
        let mut redirects = vec![];
        loop {
            let mut res = round_trip(&raw, Request::new(Full::default()), false).await?;
            let status = res.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if redirects.len() >= 5 {
                    return Err("too many redirects");
                }
                let mut locs = res.headers().get_all("location").iter();
                let loc = locs.next().and_then(|v| v.to_str().ok()).ok_or(INVALID)?;
                if locs.next().is_some() {
                    return Err(INVALID);
                }
                let next = redirect(&raw, loc)?;
                redirects.push(raw);
                raw = next;
                continue;
            }
            let meta = Metadata {
                final_url: raw,
                redirects,
                status,
                content_type: res
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .into(),
            };
            let mut w = open(&meta)?;
            while let Some(frame) = res.body_mut().frame().await {
                if let Ok(bytes) = frame.map_err(|_| FAILED)?.into_data() {
                    let n = bytes.len().min(limit);
                    w.write_all(&bytes[..n])
                        .await
                        .map_err(|_| "file operation failed")?;
                    if n < bytes.len() {
                        return Err("response exceeds byte limit");
                    }
                    limit -= n;
                }
            }
            w.flush().await.map_err(|_| "file operation failed")?;
            return Ok((meta, w));
        }
    })
    .await
    .map_err(|_| FAILED)?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_and_mixed() {
        for h in "localhost LOCALHOST. api.localhost 0.0.0.0 0.3.2.1 127.0.0.1 10.0.0.1 172.17.0.1 192.168.0.1 100.64.0.1 169.254.169.254 192.0.2.1 198.18.1.1 198.51.100.1 203.0.113.1 224.0.0.1 240.1.1.1 [::] [::1] [fe80::1] [ff02::1] [fc00::1] [::ffff:127.0.0.1] [::ffff:8.8.8.8%25eth0] [::ffff:100.127.0.1] [2001:db8::1] [2001:4860::1%25eth0] 0177.0.0.1 127.1 0x7f000001 2130706433 8.8.8.8. user@example.org example.org:8080 example.org:".split_whitespace(){assert!(parse(&format!("http://{h}")).is_err(),"{h}")}
        assert!(pin([
            "8.8.8.8:80".parse().expect("parse test input"),
            "[::ffff:10.1.2.3]:80".parse().expect("parse test input")
        ]
        .into_iter())
        .is_err());
        for host in ["169.254.169.254", "10.0.0.1", "127.0.0.2"] {
            assert!(syntax(&format!("http://{host}"), true).is_err())
        }
        assert!(parse("http://[::ffff:8.8.8.8]:80/").is_ok());
    }
    #[test]
    fn redirect_rechecks_each_authority() {
        let first = redirect("https://example.org/start", "../next")
            .expect("redirect rechecks each authority fixture");
        let second = redirect(&first, "//example.com/end")
            .expect("redirect rechecks each authority fixture");
        assert_eq!(second, "https://example.com/end");
        for hop in [&first, &second] {
            for host in [
                "127.0.0.1",
                "10.0.0.1",
                "172.31.1.1",
                "192.168.1.1",
                "100.64.0.1",
                "169.254.169.254",
                "[::1]",
                "[fd00::1]",
                "[fe80::1]",
                "[::ffff:127.0.0.1]",
                "[::ffff:a00:1]",
                "[::ffff:100.64.0.1]",
                "2130706433",
                "example.com@localhost",
            ] {
                for prefix in ["http://", "https://", "//"] {
                    assert!(
                        redirect(hop, &format!("{prefix}{host}/")).is_err(),
                        "{host}"
                    );
                }
            }
            for loc in [
                "file:///tmp/test",
                "ftp://example.org/",
                "data:,hello",
                "javascript:void(0)",
                "///127.0.0.1",
                "https:/example.com",
                "//localhost:80",
            ] {
                assert!(redirect(hop, loc).is_err(), "{loc}");
            }
        }
    }
    #[tokio::test]
    async fn single_hop() {
        use tokio::io::AsyncReadExt;
        let server = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("async test operation");
        let host = format!(
            "localhost:{}",
            server.local_addr().expect("single hop fixture").port()
        );
        let url = format!("http://{host}/");
        assert!(round_trip(&url, Request::default(), false).await.is_err());
        let task = tokio::spawn(async move {
            let (mut s, _) = server.accept().await.expect("async test operation");
            let mut b = [0; 1024];
            let n = s.read(&mut b).await.expect("async test operation");
            assert!(String::from_utf8_lossy(&b[..n]).contains(&host));
            s.write_all(
                b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1/\r\nContent-Length: 0\r\n\r\n",
            )
            .await
            .expect("async test operation")
        });
        let res = round_trip(&url, Request::default(), true)
            .await
            .expect("async test operation");
        assert_eq!(res.status(), 302);
        assert!(redirect(
            "https://example.com/",
            res.headers()["location"]
                .to_str()
                .expect("single hop fixture")
        )
        .is_err());
        task.await.expect("async test operation");
    }
}
