use super::*;
use crate::safehttp;
use http_body_util::{BodyExt, Full};
use hyper::{body::Bytes, Request};
use rustls::{
    client::{
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        WebPkiServerVerifier,
    },
    pki_types::{CertificateDer, ServerName, UnixTime},
    DigitallySignedStruct, Error, SignatureScheme,
};
use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::{
    net::{lookup_host, TcpStream},
    time::timeout,
};

pub(super) async fn run(path: &str, q: &Query) -> Result<Value> {
    match path {
        "probe" => probe(q).await,
        "system/http-client" => timeout(Duration::from_secs(10), Box::pin(http(q))).await?,
        "system/dns" => dns(hostname(q)?).await,
        _ => timeout(Duration::from_secs(8), Box::pin(tls(q))).await?,
    }
}
fn hostname(q: &Query) -> Result<&str> {
    let h = ["host", "input", "target"]
        .into_iter()
        .map(|k| q.s(k))
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .trim();
    let h = h.strip_suffix('.').unwrap_or(h);
    ensure!(
        h.len() <= 253
            && h.split('.').all(|part| !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            && h.contains('.')
            && h.parse::<IpAddr>().is_err()
            && safehttp::parse(&format!("https://{h}")).is_ok(),
        "expected a fully qualified hostname"
    );
    Ok(h)
}
async fn check(t: &str) -> Result<()> {
    let (scheme, addr) = t.split_once(':').unwrap_or((t, ""));
    let addr = addr.strip_prefix("//").unwrap_or(addr);
    match scheme {
        "file" => {
            tokio::fs::metadata(addr).await?;
        }
        "tcp" => {
            TcpStream::connect(addr).await?;
        }
        "dns" => {
            ensure!(
                lookup_host((addr, 0)).await?.next().is_some(),
                "hostname lookup failed"
            );
        }
        "http" | "https" => {
            let mut url = t.to_string();
            for _ in 0..10 {
                let r = safehttp::round_trip(&url, Request::new(Full::new(Bytes::new())), true)
                    .await
                    .map_err(anyhow::Error::msg)?;
                let status = r.status();
                ensure!(status.as_u16() < 400, "{status}");
                if matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
                    if let Some(loc) = r.headers().get("location") {
                        url = url::Url::parse(&url)?.join(loc.to_str()?)?.to_string();
                        safehttp::parse(&url).map_err(anyhow::Error::msg)?;
                        continue;
                    }
                }
                return Ok(());
            }
            bail!("stopped after 10 redirects")
        }
        _ => bail!("use tcp://, http(s)://, dns:// or file:"),
    }
    Ok(())
}
async fn probe(q: &Query) -> Result<Value> {
    ensure!((0..=100).contains(&q.n("samples")), "choose 1–100 samples");
    let n = q.n("samples").max(1) as usize;
    let mut times = vec![];
    let mut ok = 0;
    let mut m = json!({});
    for _ in 0..n {
        let start = Instant::now();
        let result = timeout(Duration::from_secs(3), check(q.s("target"))).await;
        times.push(start.elapsed().as_secs_f64() * 1000.);
        match result {
            Ok(Ok(())) => ok += 1,
            Ok(Err(e)) => m["last_error"] = json!(e.to_string()),
            Err(_) => m["last_error"] = json!("context deadline exceeded"),
        }
    }
    m["latencies_ms"] = json!(times);
    times.sort_by(f64::total_cmp);
    m["success_rate"] = json!(ok as f64 / n as f64);
    m["min_ms"] = json!(times[0]);
    m["max_ms"] = json!(times[n - 1]);
    m["p50_ms"] = json!(times[(n - 1) / 2]);
    m["p95_ms"] = json!(times[(95 * n).div_ceil(100) - 1]);
    Ok(m)
}
async fn dns(h: &str) -> Result<Value> {
    use hickory_resolver::{
        proto::rr::{RData, RecordType as T},
        TokioResolver,
    };
    let resolver = TokioResolver::builder_tokio()?.build();
    let name = format!("{h}.");
    let mut out = json!({});
    let mut errors = json!({});
    let end = tokio::time::Instant::now() + Duration::from_secs(6);
    for ty in [T::A, T::AAAA, T::CNAME, T::MX, T::TXT, T::NS] {
        let k = ty.to_string();
        let mut values = vec![];
        match tokio::time::timeout_at(end, resolver.lookup(name.as_str(), ty)).await {
            Ok(Ok(records)) => {
                for v in records.iter() {
                    values.push(match v {
                        RData::MX(r) => {
                            json!({"Host":r.exchange().to_string(),"Pref":r.preference()})
                        }
                        RData::TXT(r) => json!(String::from_utf8_lossy(&r.txt_data().concat())),
                        RData::NS(r) => json!({"Host":r.to_string()}),
                        _ => json!(v.to_string()),
                    })
                }
            }
            Ok(Err(e)) => {
                if ty == T::CNAME && (!out["A"].is_null() || !out["AAAA"].is_null()) {
                    values.push(json!(name))
                } else {
                    errors[&k] = json!(e.to_string())
                }
            }
            Err(_) => errors[&k] = json!("context deadline exceeded"),
        }
        out[&k] = if ty == T::CNAME {
            values.pop().unwrap_or(json!(""))
        } else if values.is_empty() {
            Value::Null
        } else {
            Value::Array(values)
        };
    }
    if errors.as_object().is_some_and(|e| !e.is_empty()) {
        out["errors"] = errors
    }
    Ok(out)
}
fn quote(v: &str) -> String {
    format!("'{}'", v.replace('\'', "'\\''"))
}
const BODY: usize = 2 << 20;
// Retain JSON number spelling, key order and escapes. Stop before indentation
// can turn a small nested response into a large allocation.
fn pretty(b: &[u8]) -> Option<Vec<u8>> {
    serde_json::from_slice::<&serde_json::value::RawValue>(b).ok()?;
    let mut out = vec![];
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut last = 0;
    for &c in b {
        if quoted {
            out.push(c);
            if escaped {
                escaped = false
            } else if c == b'\\' {
                escaped = true
            } else if c == b'"' {
                quoted = false
            }
        } else {
            if c.is_ascii_whitespace() {
                continue;
            }
            let close = matches!(c, b'}' | b']');
            if close {
                depth -= 1
            }
            let open = matches!(last, b'{' | b'[');
            if last == b',' || open != close {
                out.push(10);
                out.resize(out.len() + depth * 2, 32)
            }
            out.push(c);
            if c == b':' {
                out.push(32)
            }
            if matches!(c, b'{' | b'[') {
                depth += 1
            }
            quoted = c == b'"';
            last = c;
        }
        if out.len() > BODY {
            return None;
        }
    }
    Some(out)
}
async fn http(q: &Query) -> Result<Value> {
    let start = Instant::now();
    let method = q.s("method");
    let url = q.s("url");
    let body = q.s("body");
    ensure!(
        matches!(method, "GET" | "POST" | "PATCH" | "PUT" | "DELETE" | "HEAD"),
        "unsupported method"
    );
    let mut curl = if method == "HEAD" {
        "curl -g --max-time 10 -I".to_owned()
    } else {
        format!("curl -g --max-time 10 -X {method}")
    };
    let mut req = Request::builder()
        .method(method)
        .body(Full::new(Bytes::copy_from_slice(body.as_bytes())))?;
    if let Some(headers) = q.0["headers"].as_object() {
        for (k, v) in headers {
            ensure!(
                !matches!(
                    k.to_ascii_lowercase().as_str(),
                    "host"
                        | "connection"
                        | "transfer-encoding"
                        | "content-length"
                        | "upgrade"
                        | "trailer"
                        | "proxy-authorization"
                        | "proxy-connection"
                        | "x-toolbench-token"
                ),
                "reserved header: {k}"
            );
            let v = v.as_str().unwrap_or_default();
            let name = hyper::header::HeaderName::from_bytes(k.as_bytes())?;
            ensure!(!req.headers().contains_key(&name), "duplicate header: {k}");
            req.headers_mut().insert(name, v.parse()?);
            curl.push_str(&format!(" -H {}", quote(&format!("{k}: {v}"))))
        }
    }
    if !body.is_empty() {
        curl.push_str(&format!(" --data-raw {}", quote(body)))
    }
    curl.push_str(&format!(" -- {}", quote(url)));
    let decompress = method != "HEAD"
        && !req.headers().contains_key("accept-encoding")
        && !req.headers().contains_key("range");
    if decompress {
        req.headers_mut().insert(
            "accept-encoding",
            hyper::header::HeaderValue::from_static("gzip"),
        );
    }
    // Single round trip. Return redirect responses without contacting Location.
    let mut res = safehttp::round_trip(url, req, q.b("allow_loopback"))
        .await
        .map_err(anyhow::Error::msg)?;
    let mut data = vec![];
    while let Some(f) = res.body_mut().frame().await {
        if let Ok(b) = f?.into_data() {
            ensure!(data.len() + b.len() <= BODY, "response exceeds 2 MiB");
            data.extend_from_slice(&b)
        }
    }
    if decompress
        && res
            .headers()
            .get("content-encoding")
            .is_some_and(|h| h.as_bytes().eq_ignore_ascii_case(b"gzip"))
        && !data.is_empty()
    {
        let mut plain = vec![];
        flate2::read::MultiGzDecoder::new(&data[..])
            .take((BODY + 1) as u64)
            .read_to_end(&mut plain)?;
        ensure!(plain.len() <= BODY, "response exceeds 2 MiB");
        res.headers_mut().remove("content-length");
        res.headers_mut().remove("content-encoding");
        data = plain;
    }
    let mut headers = BTreeMap::<String, Vec<String>>::new();
    for (k, v) in res.headers() {
        if matches!(k.as_str(), "transfer-encoding" | "connection") {
            continue;
        }
        let name = k
            .as_str()
            .split('-')
            .map(|s| {
                if s.is_empty() {
                    String::new()
                } else {
                    s[..1].to_uppercase() + &s[1..]
                }
            })
            .collect::<Vec<_>>()
            .join("-");
        headers
            .entry(name)
            .or_default()
            .push(String::from_utf8_lossy(v.as_bytes()).into_owned())
    }
    let content_type = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let data = pretty(&data).unwrap_or(data);
    Ok(
        json!({"status":res.status().as_u16(),"duration_ms":start.elapsed().as_millis(),"headers":headers,"content_type":content_type,"body":String::from_utf8_lossy(&data),"curl":curl}),
    )
}
// Inspection only. Report chain validation separately, retain handshake
// signature verification and never expose the stream to application code.
#[derive(Debug)]
struct Inspector {
    verifier: Arc<WebPkiServerVerifier>,
    failure: OnceLock<String>,
}
impl ServerCertVerifier for Inspector {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if let Err(e) = self
            .verifier
            .verify_server_cert(cert, chain, name, ocsp, now)
        {
            let _ = self.failure.set(e.to_string());
        }
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        b: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.verifier.verify_tls12_signature(b, c, s)
    }
    fn verify_tls13_signature(
        &self,
        b: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.verifier.verify_tls13_signature(b, c, s)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.verifier.supported_verify_schemes()
    }
}
fn pin(ips: impl Iterator<Item = SocketAddr>) -> Result<SocketAddr> {
    let mut first = None;
    for addr in ips {
        ensure!(
            safehttp::public(addr.ip()) && !matches!(addr,SocketAddr::V6(v) if v.scope_id()!=0),
            "non-public address"
        );
        first.get_or_insert(SocketAddr::new(addr.ip().to_canonical(), addr.port()));
    }
    first.ok_or_else(|| anyhow!("hostname lookup failed"))
}
async fn tls(q: &Query) -> Result<Value> {
    let h = hostname(q)?;
    let port = match q.n("port") {
        0 | 443 => 443,
        8443 => 8443,
        _ => bail!("expected port 443 or 8443"),
    };
    let addr = pin(lookup_host((format!("{h}."), port))
        .await
        .map_err(|_| anyhow!("hostname lookup failed"))?)?;
    let stream = TcpStream::connect(addr).await.map_err(|e| anyhow!("{e}"))?;
    handshake(h, stream).await
}
async fn handshake(h: &str, stream: TcpStream) -> Result<Value> {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let verifier =
        WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone()).build()?;
    let inspector = Arc::new(Inspector {
        verifier,
        failure: OnceLock::new(),
    });
    let mut cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(inspector.clone())
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let conn = tokio_rustls::TlsConnector::from(Arc::new(cfg))
        .connect(ServerName::try_from(h.to_owned())?, stream)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    let state = conn.get_ref().1;
    let chain = state
        .peer_certificates()
        .unwrap_or_default()
        .iter()
        .map(|b| crypto::peer(b))
        .collect::<Result<Vec<_>>>()?;
    ensure!(!chain.is_empty(), "missing TLS certificate chain");
    let version = match state.protocol_version() {
        Some(rustls::ProtocolVersion::TLSv1_3) => "TLS 1.3",
        Some(rustls::ProtocolVersion::TLSv1_2) => "TLS 1.2",
        _ => bail!("unknown TLS version"),
    };
    let cipher = format!(
        "{:?}",
        state
            .negotiated_cipher_suite()
            .ok_or_else(|| anyhow!("missing TLS cipher suite"))?
            .suite()
    )
    .replace("TLS13_", "TLS_");
    let mut out = json!({"version":version,"cipher_suite":cipher,"alpn":String::from_utf8_lossy(state.alpn_protocol().unwrap_or_default()),"verified":inspector.failure.get().is_none(),"chain":chain});
    if let Some(err) = inspector.failure.get() {
        out["verification_error"] = json!(err)
    }
    Ok(out)
}
#[test]
fn destinations_and_indent() {
    let public = "8.8.8.8:443"
        .parse::<SocketAddr>()
        .expect("destinations and indent fixture");
    for ip in [
        "127.0.0.1",
        "10.1.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "::ffff:127.0.0.1",
        "fe80::1",
        "fc00::1",
    ] {
        assert!(pin([
            public,
            SocketAddr::new(ip.parse().expect("parse test input"), 443)
        ]
        .into_iter())
        .is_err())
    }
    assert!(pretty(&[vec![b'['; 2000], vec![b']'; 2000]].concat()).is_none());
    assert_eq!(
        pretty(br#"{"b":[],"a":"x"}"#).expect("destinations and indent fixture"),
        b"{\n  \"b\": [],\n  \"a\": \"x\"\n}"
    );
    assert_eq!(quote("it's"), "'it'\\''s'");
}
#[tokio::test(flavor = "current_thread")]
async fn untrusted_chain() -> Result<()> {
    use rustls::pki_types::PrivatePkcs8KeyDer;
    let key = rcgen::KeyPair::generate()?;
    let cert = rcgen::CertificateParams::new(vec!["site.example".into()])?.self_signed(&key)?;
    #[allow(deprecated)]
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(
        vec![cert.der().clone()],
        PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
    )?;
    config.alpn_protocols = vec![b"h2".to_vec()];
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("async test operation");
        tokio_rustls::TlsAcceptor::from(Arc::new(config))
            .accept(stream)
            .await
            .expect("async test operation")
    });
    let v = handshake("site.example", TcpStream::connect(addr).await?).await?;
    assert_eq!(v["verified"], false);
    assert_eq!(v["alpn"], "h2");
    assert!(v["verification_error"].is_string());
    assert_eq!(
        v["chain"][0]["sha256"],
        HEXUPPER.encode(&Sha256::digest(cert.der()))
    );
    server.await?;
    Ok(())
}
