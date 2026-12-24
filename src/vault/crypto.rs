use super::*;
use crate::auth2fa::bytes;
use ring::{aead::*, pbkdf2};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};
const MAX: usize = 4 << 20;
pub(super) const BAD: &str = "incorrect password or damaged vault";
pub(super) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|_| "OS randomness unavailable")?;
    Ok(b)
}
#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Envelope {
    pub version: i64,
    iterations: i64,
    #[serde(with = "bytes")]
    salt: Vec<u8>,
    #[serde(with = "bytes")]
    wrapped: Vec<u8>,
    #[serde(with = "bytes")]
    payload: Vec<u8>,
}
pub(super) type Key = Zeroizing<Vec<u8>>;
fn cipher(key: &[u8]) -> Result<LessSafeKey> {
    UnboundKey::new(&AES_256_GCM, key)
        .map(LessSafeKey::new)
        .map_err(|_| BAD)
}
impl Envelope {
    fn aad(&self) -> Aad<Vec<u8>> {
        // Go marshals just the embedded header, in declaration order.
        Aad::from(
            format!(
                r#"{{"version":{},"iterations":{},"salt":"{}"}}"#,
                self.version,
                self.iterations,
                data_encoding::BASE64.encode(&self.salt)
            )
            .into_bytes(),
        )
    }
    fn derive(&self, p: &str) -> Result<Key> {
        let mut key = Zeroizing::new(vec![0; 32]);
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            std::num::NonZeroU32::new(u32::try_from(self.iterations).map_err(|_| BAD)?)
                .ok_or(BAD)?,
            &self.salt,
            p.as_bytes(),
            &mut key,
        );
        Ok(key)
    }
    fn seal(&self, key: &[u8], mut plain: Key) -> Result<Vec<u8>> {
        let nonce = random::<12>()?;
        let tag = cipher(key)?
            .seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), self.aad(), &mut plain)
            .map_err(|_| "cannot encrypt vault")?;
        Ok([nonce.as_slice(), &plain, tag.as_ref()].concat())
    }
    fn open(&self, key: &[u8], data: &[u8]) -> Result<Key> {
        let (nonce, ciphertext) = data.split_at_checked(12).ok_or(BAD)?;
        let mut b = Zeroizing::new(ciphertext.to_vec());
        let n = cipher(key)?
            .open_in_place(
                Nonce::try_assume_unique_for_key(nonce).map_err(|_| BAD)?,
                self.aad(),
                &mut b,
            )
            .map_err(|_| BAD)?
            .len();
        b.truncate(n);
        Ok(b)
    }
    pub(super) fn wrap(p: &str, key: &[u8], iterations: i64) -> Result<Self> {
        let mut e = Self {
            version: 1,
            iterations,
            salt: random::<16>()?.into(),
            ..Self::default()
        };
        e.wrapped = e.seal(&e.derive(p)?, Zeroizing::new(key.into()))?;
        Ok(e)
    }
    pub(super) fn decrypt(&self, p: &str, floor: i64) -> Result<(Key, Payload)> {
        if self.version != 1
            || !(floor..=2000000).contains(&self.iterations)
            || self.salt.len() != 16
            || self.wrapped.len() != 60
            || !(28..=MAX).contains(&self.payload.len())
        {
            return Err(BAD);
        }
        let key = self.open(&self.derive(p)?, &self.wrapped)?;
        let b = self.open(&key, &self.payload)?;
        let mut data: Payload = if b.first() == Some(&b'[') {
            Payload {
                accounts: serde_json::from_slice(&b).map_err(|_| BAD)?,
                notes: vec![],
            }
        } else {
            serde_json::from_slice(&b).map_err(|_| BAD)?
        };
        data.validate()?;
        Ok((key, data))
    }
    pub(super) fn encrypt(&mut self, key: &[u8], data: &Payload) -> Result<()> {
        // Keep even a partially serialized payload under a drop guard.
        let mut plain = Zeroizing::new(Vec::new());
        if data.notes.is_empty() {
            serde_json::to_writer(&mut *plain, &data.accounts)
        } else {
            serde_json::to_writer(&mut *plain, data)
        }
        .map_err(|_| "cannot serialize vault")?;
        self.payload = self.seal(key, plain)?;
        Ok(())
    }
}
pub(super) fn read(path: &Path) -> io::Result<Envelope> {
    let st = fs::symlink_metadata(path)?;
    if !st.is_file() {
        return Err(io::Error::other(BAD));
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = options.open(path)?;
    if !f.metadata()?.is_file() {
        return Err(io::Error::other(BAD));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let cur = f.metadata()?;
        if (cur.dev(), cur.ino()) != (st.dev(), st.ino()) {
            return Err(io::Error::other(BAD));
        }
    }
    let mut b = vec![];
    f.take(MAX as u64 + 1).read_to_end(&mut b)?;
    if b.len() <= MAX {
        if let Ok(e) = serde_json::from_slice::<Envelope>(&b) {
            if e.version == 1 {
                return Ok(e);
            }
        }
    }
    Err(io::Error::other(BAD))
}
pub(super) fn persist(path: &Path, old: &Envelope, new: &Envelope) -> io::Result<()> {
    let b = serde_json::to_vec(new)?;
    if b.len() > MAX {
        return Err(io::Error::other("vault capacity exceeded"));
    }
    if path.as_os_str().is_empty() {
        return Ok(());
    }
    let dir = parent(path);
    let mut dirs = fs::DirBuilder::new();
    dirs.recursive(true);
    let mut opts = File::options();
    opts.write(true).read(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        dirs.mode(0o700);
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(0);
    }
    dirs.create(dir)?;
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    let _lock = opts.open(name)?;
    #[cfg(unix)]
    _lock.try_lock()?;
    match read(path) {
        Ok(current) if &current == old => (),
        Err(e) if old.version == 0 && e.kind() == io::ErrorKind::NotFound => (),
        _ => return Err(io::Error::other("vault changed on disk")),
    }
    let mut f = tempfile::Builder::new()
        .prefix(".vault-")
        .tempfile_in(dir)?;
    f.write_all(&b)?;
    f.as_file().sync_all()?;
    f.persist(path)?;
    Ok(())
}
pub(super) fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
