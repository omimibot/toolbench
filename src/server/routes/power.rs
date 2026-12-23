use super::*;
use crate::tools::{self, Route};
impl App {
    pub(in crate::server) async fn power(
        &self,
        req: Request<Incoming>,
        deadline: Instant,
        route: Route,
    ) -> Reply {
        let allowed = if req.uri().path() == "/api/dev/units" {
            if matches!(*req.method(), Method::GET | Method::HEAD) {
                return json(200, tools::catalog());
            }
            "GET, HEAD, POST"
        } else if route.limit == 0 {
            "GET, HEAD"
        } else {
            "POST"
        };
        if !allowed.split(", ").any(|m| req.method() == m) {
            let mut r = send(405, "text/plain; charset=utf-8", "Method Not Allowed\n");
            r.headers_mut()
                .insert("allow", hyper::header::HeaderValue::from_static(allowed));
            return r;
        }
        let permit = if route.general {
            let Ok(p) = self.slots.clone().try_acquire_owned() else {
                return fail(429, "busy");
            };
            Some(p)
        } else {
            None
        };
        let bytes = if route.limit == 0 {
            zeroize::Zeroizing::new(b"{}".to_vec())
        } else {
            let Some(bytes) = json::bytes(req.into_body(), deadline, route.limit).await else {
                return fail(400, json::INVALID);
            };
            bytes
        };
        // Keep network futures tied to the HTTP request so a disconnect
        // cancels the dial or probe and releases admission immediately.
        if route.network() {
            let Some(q) = route.decode(&bytes) else {
                return fail(400, json::INVALID);
            };
            drop(bytes);
            return match Box::pin(route.request(&q)).await {
                Ok(v) => json(200, v),
                Err(e) => fail(400, &e.to_string()),
            };
        }
        let renamer = self.renamer.clone();
        let run = move || {
            let _permit = permit;
            let Some(q) = route.decode(&bytes) else {
                return fail(400, json::INVALID);
            };
            drop(bytes);
            match tools::run(route, &q, &renamer) {
                Ok(v) => json(200, v),
                Err(e) if e.is::<std::io::Error>() || e.is::<walkdir::Error>() => {
                    fail(400, "file operation failed")
                }
                Err(e) => fail(400, &e.to_string()),
            }
        };
        spawn_blocking(run).await.unwrap_or_else(|_| internal())
    }
}
