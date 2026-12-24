mod share;
mod studio;
use super::*;
use serde_json::Value;
mod links;
mod vault;
fn reply(result: Result<Value, &'static str>) -> Reply {
    match result {
        Ok(v) => json(200, v),
        Err(crate::vault::SESSION) => fail(401, crate::vault::SESSION),
        Err(e) => fail(400, e),
    }
}
impl App {
    pub(super) async fn handle_vault_or_links(
        &self,
        req: Request<Incoming>,
        deadline: Instant,
    ) -> Reply {
        let (get, post) = (
            matches!(*req.method(), Method::GET | Method::HEAD),
            req.method() == Method::POST,
        );
        let is_vault = req.uri().path().starts_with("/api/vault/");
        let path = req
            .uri()
            .path()
            .splitn(4, '/')
            .nth(3)
            .unwrap_or_default()
            .to_owned();
        let allow = match (is_vault, path.as_str()) {
            (true, "notes") => "GET, HEAD, POST",
            (true, "status" | "codes") | (false, "media/status") => "GET, HEAD",
            (
                true,
                "notes/delete" | "init" | "unlock" | "lock" | "password" | "accounts"
                | "accounts/delete" | "hotp/next" | "import/preview" | "import/commit" | "qr"
                | "backup/export" | "backup/import" | "export/migration" | "export/uri",
            )
            | (
                false,
                "parse" | "inspect" | "media/probe" | "media/download" | "media/transcode"
                | "media/cancel",
            ) => "POST",
            _ => return missing(),
        };
        if !(get && allow.contains("GET") || post && allow.contains("POST")) {
            let mut r = send(405, "text/plain; charset=utf-8", "Method Not Allowed\n");
            r.headers_mut()
                .insert("allow", hyper::header::HeaderValue::from_static(allow));
            return r;
        }
        if is_vault && req.uri().query().is_some_and(|q| !q.is_empty()) {
            return fail(400, "query parameters are not supported");
        }
        let (parts, body) = req.into_parts();
        let limit = if !is_vault {
            64 << 10
        } else if path == "backup/import" {
            5 << 20
        } else {
            128 << 10
        };
        let data = if post {
            let Some(v) = json::limited(body, deadline, limit).await else {
                return fail(400, json::INVALID);
            };
            v
        } else {
            serde_json::json!({})
        };
        if is_vault {
            Box::pin(self.vault_route(path, get, data, &parts.headers)).await
        } else {
            reply(Box::pin(self.link_route(&path, data)).await)
        }
    }
}
mod power;
