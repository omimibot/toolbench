use super::*;
use crate::{
    auth2fa::{self, Account, INVALID},
    qrcode,
    vault::{redact, Envelope, Manager, Note, BUSY},
};
use serde_json::json;
use zeroize::{Zeroize, Zeroizing};
#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    #[serde(default)]
    password: String,
    #[serde(default)]
    newpassword: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    uri: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    issuer: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    algorithm: String,
    #[serde(default)]
    secret: String,
    #[serde(default)]
    encoding: String,
    #[serde(default)]
    counter: String,
    #[serde(default)]
    digits: i64,
    #[serde(default)]
    period: i64,
    #[serde(default)]
    steam: Vec<i64>,
    #[serde(default)]
    backup: Envelope,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    tags: Vec<String>,
}
impl Drop for Query {
    fn drop(&mut self) {
        self.password.zeroize();
        self.newpassword.zeroize();
        self.secret.zeroize();
        self.uri.zeroize();
        self.body.zeroize();
        self.title.zeroize();
        self.tags.zeroize();
    }
}
impl Query {
    fn accounts(&self) -> Result<Vec<Account>, &'static str> {
        if !self.uri.is_empty() {
            let mut list = auth2fa::preview(&self.uri)?;
            for &i in &self.steam {
                let a = list
                    .get_mut(i as usize)
                    .filter(|a| a.suggest_steam)
                    .ok_or(INVALID)?;
                a.kind = "steam".into();
                a.validate_import()?;
            }
            return Ok(list);
        }
        let mut a = Account::default();
        a.name = self.name.clone();
        a.issuer = self.issuer.clone();
        a.kind = self.kind.clone();
        a.algorithm = self.algorithm.clone();
        a.digits = self.digits;
        a.period = self.period;
        if !self.counter.is_empty() {
            a.counter = auth2fa::counter(&self.counter)?
        }
        a.secret = auth2fa::decode_secret(&self.secret, &self.encoding)?;
        a.validate_import()?;
        Ok(vec![a])
    }
    fn execute(
        &self,
        v: &mut Manager,
        path: &str,
        get: bool,
        t: &str,
    ) -> Result<Value, &'static str> {
        let p = &self.password;
        let id = &self.id;
        match path {
            "status" => return Ok(json!({"state":v.state()})),
            "init" => v.init(p)?,
            "unlock" => return Ok(json!({"session":v.unlock(p)?})),
            "password" => v.change(t, p, &self.newpassword)?,
            "lock" => v.lock(t)?,
            "codes" => return v.codes(t),
            "accounts/delete" => v.delete(t, id)?,
            "hotp/next" => return Ok(json!({"code":v.next(t,id)?})),
            "backup/export" => return Ok(json!({"backup":v.export(t)?})),
            "backup/import" => v.restore(t, p, self.backup.clone())?,
            "export/migration" => return Ok(json!({"uri":v.migration_uri(t,&self.ids)?})),
            "export/uri" => return Ok(json!({"uri":v.uri(t,id)?})),
            "qr" => return Ok(json!({"image":qrcode::image(&Zeroizing::new(v.uri(t,id)?))?})),
            "notes" if get => return Ok(json!({"notes":v.notes(t)?})),
            "notes" | "notes/delete" => {
                let n = Note {
                    id: id.clone(),
                    title: self.title.clone(),
                    tags: self.tags.clone(),
                    body: self.body.clone(),
                    updated_at: String::new(),
                };
                return Ok(json!({"note":v.edit_note(t,n,path=="notes/delete")?}));
            }
            "accounts" | "import/preview" | "import/commit" => {
                v.check(t)?;
                if path != "accounts" && self.uri.is_empty() {
                    return Err(INVALID);
                }
                let list = self.accounts()?;
                if path == "import/preview" {
                    return Ok(json!({"accounts":list.iter().map(redact).collect::<Vec<_>>()}));
                }
                let total = list.len();
                let added = v.import(t, list)?;
                return Ok(json!({"added":added,"skipped":total-added}));
            }
            _ => unreachable!(),
        }
        Ok(json!({}))
    }
}
impl App {
    pub(super) async fn vault_route(
        &self,
        path: String,
        get: bool,
        data: Value,
        headers: &hyper::HeaderMap,
    ) -> Reply {
        let Ok(q) = serde_json::from_value::<Query>(data) else {
            return fail(400, super::json::INVALID);
        };
        let mut tokens = headers.get_all("x-vault-session").iter();
        let token = Zeroizing::new(
            tokens
                .next()
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_owned(),
        );
        if tokens.next().is_some() {
            return fail(400, "ambiguous vault session");
        }
        let vault = self.vault.clone();
        spawn_blocking(move || {
            let mut guard = if matches!(
                path.as_str(),
                "init" | "unlock" | "password" | "backup/import"
            ) {
                let Ok(v) = vault.try_lock() else {
                    return fail(400, BUSY);
                };
                v
            } else {
                match vault.lock() {
                    Ok(v) => v,
                    Err(_) => return internal(),
                }
            };
            reply(q.execute(&mut guard, &path, get, &token))
        })
        .await
        .unwrap_or_else(|_| internal())
    }
}
