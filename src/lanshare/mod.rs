//! LAN sessions own their listener, credentials and tasks independently of the UI.
mod discovery;
mod files;
mod http;
pub use files::filename;
use files::Item;
pub(crate) use files::{check as check_path, identity as file_id, open as open_file};
use ring::hmac;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};
use tokio::{
    net::TcpListener,
    sync::Semaphore,
    task::{spawn_blocking, JoinHandle},
};
use tokio_util::sync::CancellationToken;
type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn random(n: usize) -> Result<String> {
    let mut b = vec![0; n];
    getrandom::fill(&mut b).map_err(err)?;
    Ok(data_encoding::HEXLOWER.encode(&b))
}
fn timestamp(t: SystemTime) -> String {
    time::OffsetDateTime::from(t)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
fn array(a: Vec<Value>) -> Value {
    if a.is_empty() {
        Value::Null
    } else {
        Value::Array(a)
    }
}
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    interface: String,
    paths: Vec<PathBuf>,
    allow_upload: bool,
    receive_dir: String,
    ttl_minutes: i64,
    max_upload_mb: i64,
    discoverable: bool,
}
#[derive(Default)]
struct History {
    received: Vec<Value>,
    log: Vec<Value>,
    inbox: PathBuf,
}
#[derive(Default)]
struct State {
    pin: String,
    pin_expiry: Option<SystemTime>,
    failures: usize,
    bad: HashMap<String, Vec<Instant>>,
    tokens: HashSet<Vec<u8>>,
    files: Vec<Arc<Item>>,
    history: History,
    peers: HashMap<String, (Instant, Value)>,
}
impl State {
    fn rotate(&mut self) -> Result<()> {
        loop {
            let n = getrandom::u32().map_err(err)?;
            if n >= 4_294_000_000 {
                continue;
            }
            let p = format!("{:06}", n % 1_000_000);
            if p != self.pin {
                self.pin = p;
                break;
            }
        }
        self.pin_expiry = Some(SystemTime::now() + Duration::from_secs(120));
        self.failures = 0;
        self.bad.clear();
        Ok(())
    }
    fn files(&self) -> Value {
        array(self.files.iter().map(|i| i.info()).collect())
    }
}
struct Session {
    id: String,
    key: hmac::Key,
    urls: Vec<String>,
    expires: SystemTime,
    limit: u64,
    allow: bool,
    discover: bool,
    state: Mutex<State>,
    downloads: Arc<Semaphore>,
    uploads: Semaphore,
    stop: CancellationToken,
}
impl Session {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn key(&self, t: &str) -> Vec<u8> {
        hmac::sign(&self.key, t.as_bytes()).as_ref().to_vec()
    }
    fn record(&self, t: Value) {
        let mut st = self.state();
        st.history.log.push(t);
        if st.history.log.len() > 200 {
            st.history.log.remove(0);
        }
    }
}
struct Active {
    session: Arc<Session>,
    task: JoinHandle<()>,
}
impl Drop for Active {
    fn drop(&mut self) {
        self.session.stop.cancel()
    }
}
#[derive(Default)]
struct Control {
    current: Option<Active>,
    staged: Vec<Arc<Item>>,
    temp: Option<Arc<tempfile::TempDir>>,
    last: History,
    closed: bool,
}
#[derive(Default, Clone)]
pub struct Manager(Arc<tokio::sync::Mutex<Control>>);
impl Manager {
    pub async fn status(&self) -> Value {
        let ips = discovery::interfaces();
        let c = self.0.lock().await;
        let mut v = json!({"Interfaces":ips,"URLs":null,"Active":false,"Allow":false,"Discover":false,"Locked":false,"PIN":"","Expires":"0001-01-01T00:00:00Z","PINExpires":"0001-01-01T00:00:00Z","Peers":null,"Limit":0,"QR":""});
        let history = |v: &mut Value, h: &History| {
            v["Inbox"] = json!(h.inbox);
            v["Received"] = array(h.received.clone());
            v["Log"] = array(h.log.clone())
        };
        if let Some(active) = &c.current {
            let s = &active.session;
            let mut st = s.state();
            st.peers
                .retain(|_, (t, _)| t.elapsed() < Duration::from_secs(12));
            v["Peers"] = array(st.peers.values().map(|(_, p)| p.clone()).collect());
            v["URLs"] = json!(s.urls);
            v["Active"] = true.into();
            v["Allow"] = s.allow.into();
            v["Discover"] = s.discover.into();
            v["Locked"] = (st.failures >= 20).into();
            v["PIN"] = json!(st.pin);
            v["Expires"] = timestamp(s.expires).into();
            if let Some(expiry) = st.pin_expiry {
                v["PINExpires"] = timestamp(expiry).into();
            }
            v["Limit"] = s.limit.into();
            v["Files"] = st.files();
            history(&mut v, &st.history);
            v["QR"] = crate::qrcode::image(&s.urls[0]).unwrap_or_default().into();
        } else {
            history(&mut v, &c.last);
            v["Files"] = array(c.staged.iter().map(|f| f.info.clone()).collect());
        }
        v
    }
    pub async fn rotate(&self) -> Result<()> {
        let c = self.0.lock().await;
        c.current
            .as_ref()
            .ok_or("no active session")?
            .session
            .state()
            .rotate()?;
        Ok(())
    }
    pub async fn stage(&self, name: String, body: hyper::body::Incoming) -> Result<()> {
        let (dir, id) = {
            let mut c = self.0.lock().await;
            if c.closed {
                return Err("closed".into());
            }
            if c.temp.is_none() {
                c.temp = Some(Arc::new(
                    tempfile::Builder::new()
                        .prefix("toolbench-share-")
                        .tempdir()
                        .map_err(err)?,
                ))
            }
            (
                c.temp.clone().ok_or("missing staging directory")?,
                c.current.as_ref().map(|a| a.session.id.clone()),
            )
        };
        let mut n = 0;
        let path = files::save(dir.path(), body, 1 << 30, &mut n)
            .await
            .map_err(|e| {
                if e == 413 {
                    "http: request body too large"
                } else {
                    "staging interrupted"
                }
            })?;
        let mut item = Item::snapshot(&path)?;
        item.info["Name"] = name.into();
        let mut c = self.0.lock().await;
        if !c.temp.as_ref().is_some_and(|t| Arc::ptr_eq(t, &dir))
            || id != c.current.as_ref().map(|a| a.session.id.clone())
        {
            return Err("staging interrupted".into());
        }
        path.keep().map_err(err)?;
        if let Some(a) = &c.current {
            a.session.state().files.push(Arc::new(item))
        } else {
            c.staged.push(Arc::new(item))
        }
        Ok(())
    }
    pub async fn start(&self, mut cfg: Config) -> Result<()> {
        if cfg.ttl_minutes == 0 {
            cfg.ttl_minutes = 15
        }
        if cfg.max_upload_mb == 0 {
            cfg.max_upload_mb = 1024
        }
        if !(5..=120).contains(&cfg.ttl_minutes) || !(1..=1 << 40).contains(&cfg.max_upload_mb) {
            return Err("invalid duration or upload limit".into());
        }
        if cfg.interface.is_empty() {
            cfg.interface = "127.0.0.1".into()
        }
        let mut ips = discovery::interfaces();
        if cfg.interface == "0.0.0.0" {
            ips.rotate_left(1)
        } else if ips.contains(&cfg.interface) {
            ips = vec![cfg.interface.clone()]
        } else {
            return Err("choose an available IPv4 address".into());
        }
        let mut files = spawn_blocking(move || {
            cfg.paths
                .iter()
                .map(|p| Item::snapshot(p).map(Arc::new))
                .collect::<Result<Vec<_>>>()
        })
        .await
        .map_err(err)??;
        let mut c = self.0.lock().await;
        if c.current.is_some() || c.closed {
            return Err("share unavailable or already active".into());
        }
        let listener =
            TcpListener::bind((cfg.interface.parse::<std::net::Ipv4Addr>().map_err(err)?, 0))
                .await
                .map_err(err)?;
        let port = listener.local_addr().map_err(err)?.port();
        let id = random(16)?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, random(32)?.as_bytes());
        let mut state = State::default();
        state.rotate()?;
        if cfg.allow_upload {
            state.history.inbox = files::inbox(&cfg.receive_dir, &id)?
        }
        files.append(&mut c.staged);
        state.files = files;
        let ttl = Duration::from_secs(cfg.ttl_minutes as u64 * 60);
        let s = Arc::new(Session {
            id,
            key,
            urls: ips.iter().map(|ip| format!("http://{ip}:{port}")).collect(),
            expires: SystemTime::now() + ttl,
            limit: cfg.max_upload_mb as u64,
            allow: cfg.allow_upload,
            discover: cfg.discoverable,
            state: Mutex::new(state),
            downloads: Arc::new(Semaphore::new(4)),
            uploads: Semaphore::new(2),
            stop: CancellationToken::new(),
        });
        let session = s.clone();
        let weak = Arc::downgrade(&self.0);
        let task = tokio::spawn(async move {
            http::serve(listener, s.clone(), ttl).await;
            if !s.stop.is_cancelled() {
                if let Some(m) = weak.upgrade() {
                    let mut c = tokio::select! {
                        _ = s.stop.cancelled() => return,
                        guard = m.lock() => guard,
                    };
                    if c.current
                        .as_ref()
                        .is_some_and(|a| Arc::ptr_eq(&a.session, &s))
                    {
                        c.clear()
                    }
                }
            }
        });
        c.current = Some(Active { session, task });
        Ok(())
    }
    pub async fn stop(&self, close: bool) {
        let mut c = self.0.lock().await;
        c.closed |= close;
        if let Some(a) = &mut c.current {
            a.session.stop.cancel();
            let _ = (&mut a.task).await;
        }
        c.clear()
    }
}
impl Control {
    fn clear(&mut self) {
        if let Some(a) = self.current.take() {
            self.last = std::mem::take(&mut a.session.state().history);
        }
        self.staged.clear();
        self.temp = None
    }
}
