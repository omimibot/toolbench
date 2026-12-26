mod crypto;
use crate::auth2fa::{Account, INVALID};
pub use crypto::Envelope;
use crypto::{random, Key, BAD};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use zeroize::{ZeroizeOnDrop, Zeroizing};
pub const SESSION: &str = "vault locked or session expired";
pub const BUSY: &str = "unlock busy or rate limited, try again later";
type Result<T> = std::result::Result<T, &'static str>;
const IDLE: Duration = Duration::from_secs(300);
#[derive(Clone, Serialize, Deserialize, ZeroizeOnDrop)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub tags: Vec<String>,
    pub body: String,
    pub updated_at: String,
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct Payload {
    accounts: Vec<Account>,
    #[serde(default)]
    notes: Vec<Note>,
}
impl Payload {
    fn validate(&mut self) -> Result<()> {
        if self.accounts.len() > 2000 {
            return Err(BAD);
        }
        let mut ids = HashSet::new();
        for a in &mut self.accounts {
            a.validate().map_err(|_| BAD)?;
            if a.id.is_empty() || !ids.insert(&a.id) {
                return Err(BAD);
            }
        }
        ids.clear();
        for n in &self.notes {
            if n.id.is_empty()
                || !ids.insert(&n.id)
                || n.title.trim().is_empty()
                || OffsetDateTime::parse(&n.updated_at, &Rfc3339).is_err()
            {
                return Err(BAD);
            }
        }
        Ok(())
    }
}
struct Session {
    token: Zeroizing<String>,
    key: Key,
    data: Payload,
    idle: Instant,
    end: Instant,
}
pub struct Manager {
    path: PathBuf,
    env: Envelope,
    session: Option<Session>,
    rounds: i64,
    retry: Instant,
    delay: u64,
    closed: bool,
}
fn id() -> Result<String> {
    Ok(data_encoding::HEXLOWER.encode(&random::<16>()?))
}
impl Manager {
    pub fn new(path: PathBuf) -> std::io::Result<Self> {
        let env = match crypto::read(&path) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Envelope::default(),
            Err(e) => return Err(e),
        };
        Ok(Self {
            path,
            env,
            session: None,
            rounds: 600000,
            retry: Instant::now(),
            delay: 0,
            closed: false,
        })
    }
    pub fn close(&mut self) {
        self.closed = true;
        self.session = None;
    }
    pub fn expire(&mut self) {
        if self
            .session
            .as_ref()
            .is_some_and(|s| Instant::now() >= s.idle.min(s.end))
        {
            self.session = None
        }
    }
    pub fn state(&mut self) -> &'static str {
        self.expire();
        if self.env.version == 0 {
            "uninitialized"
        } else if self.session.is_none() {
            "locked"
        } else {
            "unlocked"
        }
    }
    fn session(&mut self, t: &str, active: bool) -> Result<&Session> {
        self.expire();
        let s = self
            .session
            .as_mut()
            .filter(|s| bool::from(s.token.as_bytes().ct_eq(t.as_bytes())))
            .ok_or(SESSION)?;
        if active {
            s.idle = Instant::now() + IDLE
        }
        Ok(s)
    }
    pub fn check(&mut self, t: &str) -> Result<()> {
        self.session(t, true).map(|_| ())
    }
    pub fn lock(&mut self, t: &str) -> Result<()> {
        self.session(t, false)?;
        self.session = None;
        Ok(())
    }
    fn authorize(&self, p: &str) -> Result<()> {
        if self.closed || Instant::now() < self.retry {
            return Err(BUSY);
        }
        if !(1..=1024).contains(&p.len()) {
            return Err("password must be 1–1024 bytes");
        }
        Ok(())
    }
    fn decrypt(&mut self, p: &str, e: Option<&Envelope>) -> Result<(Key, Payload)> {
        self.authorize(p)?;
        match e.unwrap_or(&self.env).decrypt(p, self.rounds) {
            Ok(v) => {
                self.delay = 0;
                Ok(v)
            }
            Err(_) => {
                self.delay = (self.delay * 2).clamp(1, 60);
                self.retry = Instant::now() + Duration::from_secs(self.delay);
                Err(BAD)
            }
        }
    }
    fn commit(&mut self, e: Envelope) -> Result<()> {
        crypto::persist(&self.path, &self.env, &e).map_err(|_| "cannot save vault")?;
        self.env = e;
        #[cfg(unix)]
        if !self.path.as_os_str().is_empty()
            && std::fs::File::open(crypto::parent(&self.path))
                .and_then(|d| d.sync_all())
                .is_err()
        {
            self.session = None;
            return Err("cannot sync vault directory");
        }
        Ok(())
    }
    fn save(&mut self, data: Payload) -> Result<()> {
        let mut e = self.env.clone();
        e.encrypt(&self.session.as_ref().ok_or(SESSION)?.key, &data)?;
        self.commit(e)?;
        self.session.as_mut().ok_or(SESSION)?.data = data;
        Ok(())
    }
    pub fn init(&mut self, p: &str) -> Result<()> {
        if self.env.version != 0 {
            return Err("already initialized");
        }
        self.authorize(p)?;
        let mut key = Zeroizing::new([0u8; 32]);
        getrandom::fill(&mut key[..]).map_err(|_| "OS randomness unavailable")?;
        let mut e = Envelope::wrap(p, &key[..], self.rounds)?;
        e.encrypt(&key[..], &Payload::default())?;
        self.commit(e)
    }
    pub fn unlock(&mut self, p: &str) -> Result<String> {
        let (key, data) = self.decrypt(p, None)?;
        let token = data_encoding::HEXLOWER.encode(&random::<32>()?);
        let now = Instant::now();
        self.session = Some(Session {
            token: Zeroizing::new(token.clone()),
            key,
            data,
            idle: now + IDLE,
            end: now + IDLE * 6,
        });
        Ok(token)
    }
    pub fn change(&mut self, t: &str, p: &str, next: &str) -> Result<()> {
        self.check(t)?;
        self.authorize(p)?;
        self.authorize(next)?;
        self.decrypt(p, None)?;
        let s = self.session.as_ref().ok_or(SESSION)?;
        let mut e = Envelope::wrap(next, &s.key, self.rounds)?;
        e.encrypt(&s.key, &s.data)?;
        self.commit(e)
    }
    pub fn restore(&mut self, t: &str, p: &str, mut e: Envelope) -> Result<()> {
        if self.env.version != 0 {
            self.check(t)?
        }
        let (key, data) = self.decrypt(p, Some(&e))?;
        self.session = None;
        e.encrypt(&key, &data)?;
        self.commit(e)
    }
    pub fn export(&mut self, t: &str) -> Result<&Envelope> {
        self.check(t)?;
        Ok(&self.env)
    }
    pub fn codes(&mut self, t: &str) -> Result<Value> {
        let s = self.session(t, false)?;
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let entries = s
            .data
            .accounts
            .iter()
            .map(|a| {
                let mut entry = redact(a);
                if a.kind != "hotp" {
                    entry["code"] = json!(a.code(now))
                }
                entry
            })
            .collect::<Vec<_>>();
        Ok(json!({"accounts":entries,"server_time":now}))
    }
    pub fn migration_uri(&mut self, t: &str, ids: &[String]) -> Result<String> {
        let data = &self.session(t, true)?.data;
        let wanted: HashSet<_> = ids.iter().collect();
        if wanted.len() != ids.len() || ids.len() > 100 {
            return Err(INVALID);
        }
        let selected: Vec<_> = data
            .accounts
            .iter()
            .filter(|a| wanted.contains(&a.id))
            .collect();
        if selected.len() != ids.len() {
            return Err("account not found");
        }
        crate::auth2fa::migration_uri(&selected)
    }
    pub fn add(&mut self, t: &str, list: Vec<Account>) -> Result<()> {
        self.import(t, list).map(|_| ())
    }
    pub fn import(&mut self, t: &str, list: Vec<Account>) -> Result<usize> {
        let mut data = self.session(t, true)?.data.clone();
        if list.is_empty() || list.len() > 2000 {
            return Err(INVALID);
        }
        let before = data.accounts.len();
        for mut a in list {
            a.validate_import()?;
            // Ignore the moving counter so reimporting an older HOTP URI
            // cannot create a second copy with a rolled-back counter.
            if data.accounts.iter().any(|b| {
                a.kind == b.kind
                    && a.name == b.name
                    && a.issuer == b.issuer
                    && a.algorithm == b.algorithm
                    && a.digits == b.digits
                    && (a.kind == "hotp" || a.period == b.period)
                    && bool::from(a.secret.ct_eq(&b.secret))
            }) {
                continue;
            }
            if data.accounts.len() >= 2000 {
                return Err("vault account limit reached");
            }
            a.id = id()?;
            data.accounts.push(a);
        }
        let added = data.accounts.len() - before;
        if added > 0 {
            self.save(data)?;
        }
        Ok(added)
    }
    fn find(&mut self, t: &str, id: &str) -> Result<(&Payload, usize)> {
        let data = &self.session(t, true)?.data;
        let i = data
            .accounts
            .iter()
            .position(|a| a.id == id)
            .ok_or("account not found")?;
        Ok((data, i))
    }
    pub fn uri(&mut self, t: &str, id: &str) -> Result<String> {
        let (d, i) = self.find(t, id)?;
        Ok(d.accounts[i].uri())
    }
    pub fn delete(&mut self, t: &str, id: &str) -> Result<()> {
        let (d, i) = self.find(t, id)?;
        let mut next = d.clone();
        next.accounts.remove(i);
        self.save(next)
    }
    pub fn next(&mut self, t: &str, id: &str) -> Result<String> {
        let (d, i) = self.find(t, id)?;
        let mut next = d.clone();
        let a = &mut next.accounts[i];
        if a.kind != "hotp" {
            return Err(INVALID);
        }
        a.counter = a.counter.checked_add(1).ok_or("HOTP counter exhausted")?;
        let code = d.accounts[i].code(0);
        self.save(next)?;
        Ok(code)
    }
    pub fn notes(&mut self, t: &str) -> Result<&[Note]> {
        Ok(&self.session(t, true)?.data.notes)
    }
    pub fn edit_note(&mut self, t: &str, mut n: Note, remove: bool) -> Result<Note> {
        let mut next = self.session(t, true)?.data.clone();
        n.title = n.title.trim().into();
        if !remove && n.title.is_empty() {
            return Err("enter a note title");
        }
        n.updated_at = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|_| "invalid note timestamp")?;
        if n.id.is_empty() && !remove {
            n.id = id()?;
            next.notes.push(n.clone())
        } else {
            let i = next
                .notes
                .iter()
                .position(|v| v.id == n.id)
                .ok_or("note not found")?;
            if remove {
                next.notes.remove(i);
            } else {
                next.notes[i] = n.clone()
            }
        }
        self.save(next)?;
        Ok(n)
    }
}
pub fn redact(a: &Account) -> Value {
    let mut v = a.clone();
    zeroize::Zeroize::zeroize(&mut v.secret);
    json!(v)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fast(path: PathBuf) -> Manager {
        let mut m = Manager::new(path).expect("fast fixture");
        m.rounds = 10;
        m
    }
    #[test]
    fn sessions_and_backoff() {
        let mut v = fast(PathBuf::new());
        assert_eq!(v.state(), "uninitialized");
        v.init("pw").expect("sessions and backoff fixture");
        assert_eq!(v.state(), "locked");
        assert_eq!(v.unlock("bad"), Err(BAD));
        assert_eq!(v.unlock("pw"), Err(BUSY));
        v.retry = Instant::now();
        assert_eq!(v.unlock("bad"), Err(BAD));
        assert_eq!(v.delay, 2);
        v.retry = Instant::now();
        let t = v.unlock("pw").expect("sessions and backoff fixture");
        assert_eq!(v.delay, 0);
        assert_eq!(v.codes("wrong"), Err(SESSION));
        let idle = Instant::now() + Duration::from_secs(1);
        v.session.as_mut().expect("expected test value").idle = idle;
        v.codes(&t).expect("sessions and backoff fixture");
        assert_eq!(v.session.as_ref().expect("expected test value").idle, idle);
        v.check(&t).expect("sessions and backoff fixture");
        assert!(v.session.as_ref().expect("expected test value").idle > idle);
        v.session.as_mut().expect("expected test value").end = Instant::now();
        assert_eq!(v.state(), "locked");
        let t = v.unlock("pw").expect("sessions and backoff fixture");
        v.session.as_mut().expect("expected test value").idle = Instant::now();
        assert_eq!(v.codes(&t), Err(SESSION));
        v.close();
        assert_eq!(v.unlock("pw"), Err(BUSY));
    }
    #[test]
    fn hotp_exhaustion_does_not_wrap_or_write() -> Result<()> {
        let mut vault = fast(PathBuf::new());
        vault.init("pw")?;
        let token = vault.unlock("pw")?;
        let list =
            crate::auth2fa::preview("otpauth://hotp/demo?secret=MY&counter=18446744073709551615")?;
        vault.add(&token, list)?;
        let id = vault.session(&token, false)?.data.accounts[0].id.clone();
        let before = vault.env.clone();
        assert!(vault.next(&token, &id).is_err());
        assert!(vault.env == before);
        assert_eq!(
            vault.session(&token, false)?.data.accounts[0].counter,
            u64::MAX
        );
        Ok(())
    }
    #[test]
    fn durable_hotp_and_restore() {
        let d = tempfile::tempdir().expect("create test directory");
        let p = d.path().join("vault.json");
        let mut v = fast(p.clone());
        v.init("pw").expect("durable hotp and restore fixture");
        let t = v.unlock("pw").expect("durable hotp and restore fixture");
        v.add(
            &t,
            crate::auth2fa::preview(
                "otpauth://hotp/test?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&counter=0",
            )
            .expect("durable hotp and restore fixture"),
        )
        .expect("durable hotp and restore fixture");
        let codes = v.codes(&t).expect("durable hotp and restore fixture");
        assert!(!codes.to_string().contains("secret"));
        let id = codes["accounts"][0]["id"]
            .as_str()
            .expect("expected string");
        let mut other = fast(p.clone());
        let session = other
            .unlock("pw")
            .expect("durable hotp and restore fixture");
        assert_eq!(v.next(&t, id), Ok("755224".into()));
        assert!(other.next(&session, id).is_err());
        assert_eq!(
            other
                .codes(&session)
                .expect("durable hotp and restore fixture")["accounts"][0]["counter"],
            "0"
        );
        let mut reopened = fast(p);
        let t = reopened
            .unlock("pw")
            .expect("durable hotp and restore fixture");
        assert_eq!(reopened.next(&t, id), Ok("287082".into()));
        reopened
            .change(&t, "pw", "new")
            .expect("durable hotp and restore fixture");
        let backup = reopened
            .export(&t)
            .expect("durable hotp and restore fixture")
            .clone();
        let mut restored = fast(PathBuf::new());
        restored
            .restore("", "new", backup)
            .expect("durable hotp and restore fixture");
        assert_eq!(restored.state(), "locked");
        let t = restored
            .unlock("new")
            .expect("durable hotp and restore fixture");
        assert_eq!(restored.next(&t, id), Ok("359152".into()));
    }
}
