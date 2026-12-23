use http_body_util::Full;
use http_body_util::{combinators::BoxBody, BodyExt};
use hyper::{body::Bytes, Response};
pub type Reply = Response<BoxBody<Bytes, std::convert::Infallible>>;
pub fn send(status: u16, mime: &str, data: impl Into<Bytes>) -> Reply {
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .body(Full::new(data.into()).boxed())
        .expect("internal status and content type are valid")
}
pub fn json(status: u16, v: serde_json::Value) -> Reply {
    send(status, "application/json", format!("{v}\n"))
}
pub fn fail(status: u16, msg: &str) -> Reply {
    json(status, serde_json::json!({"error":msg}))
}
pub fn missing() -> Reply {
    send(404, "text/plain; charset=utf-8", "404 page not found\n")
}
