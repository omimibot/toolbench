use super::*;
impl App {
    pub(in crate::server) async fn share(
        &self,
        req: Request<Incoming>,
        deadline: Instant,
    ) -> Reply {
        let action = &req.uri().path()["/api/share/".len()..];
        match action {
            "status" => {
                return if matches!(*req.method(), Method::GET | Method::HEAD) {
                    json(200, self.share.status().await)
                } else {
                    studio::method("GET, HEAD")
                }
            }
            "stage" | "start" | "stop" | "rotate-pin" => {
                if req.method() != Method::POST {
                    return studio::method("POST");
                }
            }
            _ => return missing(),
        }
        let result = match action {
            "start" => {
                let Some(cfg) = json::read(req.into_body(), deadline)
                    .await
                    .and_then(|v| serde_json::from_value(v).ok())
                else {
                    return fail(400, json::INVALID);
                };
                self.share.start(cfg).await
            }
            "stage" => {
                if req
                    .headers()
                    .get("content-length")
                    .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                    .is_some_and(|n| n > 1 << 30)
                {
                    return fail(413, "staged file exceeds 1 GiB");
                }
                let Some(name) = crate::lanshare::filename(req.headers()) else {
                    return fail(400, "invalid filename");
                };
                tokio::time::timeout(
                    Duration::from_secs(900),
                    self.share.stage(name, req.into_body()),
                )
                .await
                .unwrap_or_else(|_| Err("staging interrupted".into()))
            }
            "rotate-pin" => self.share.rotate().await,
            _ => {
                self.share.stop(false).await;
                Ok(())
            }
        };
        match result {
            Ok(()) => json(200, true.into()),
            Err(e) => fail(400, &e),
        }
    }
}
