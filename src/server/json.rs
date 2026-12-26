use super::{
    middleware,
    response::{fail, Reply},
};
use hyper::{
    body::{Body, Incoming},
    Request,
};

use http_body_util::BodyExt;
use serde::de::{Deserializer, MapAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;
use tokio::time::{timeout_at, Instant};
pub const INVALID: &str = "invalid or oversized JSON request";
const LIMIT: usize = 1 << 20;

// Fold keys as they arrive so later case variants win in wire order.
struct Fields;
impl<'de> Visitor<'de> for Fields {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a request object")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut fields = Map::new();
        while let Some((key, value)) = map.next_entry::<String, Value>()? {
            fields.insert(key.to_ascii_lowercase(), value);
        }
        Ok(Value::Object(fields))
    }
}
pub fn decode(bytes: &[u8]) -> Option<Value> {
    let mut d = serde_json::Deserializer::from_slice(bytes);
    let v = (&mut d).deserialize_map(Fields).ok()?;
    d.end().ok()?;
    Some(v)
}
pub async fn read(req: &mut Request<Incoming>, deadline: Instant) -> Result<Value, Reply> {
    limited(req, deadline, LIMIT).await
}
pub async fn limited(
    req: &mut Request<Incoming>,
    deadline: Instant,
    limit: usize,
) -> Result<Value, Reply> {
    decode(&bytes(req, deadline, limit).await?).ok_or_else(|| fail(400, INVALID))
}
// Give clients already writing a body a chance to receive the error instead
// of a TCP reset. Never buffer rejected data or wait for an Expect handshake.
async fn discard(body: &mut Incoming, deadline: Instant) {
    let until = deadline.min(Instant::now() + std::time::Duration::from_millis(250));
    let _ = timeout_at(until, async {
        let mut remaining = 8 << 20;
        while let Some(Ok(frame)) = body.frame().await {
            if let Ok(data) = frame.into_data() {
                if data.len() >= remaining {
                    break;
                }
                remaining -= data.len();
            }
        }
    })
    .await;
}

pub async fn bytes(
    req: &mut Request<Incoming>,
    deadline: Instant,
    limit: usize,
) -> Result<zeroize::Zeroizing<Vec<u8>>, Reply> {
    let typed = middleware::json_media_type(req.headers()).map_err(|msg| fail(415, msg))?;
    let too_large = || {
        if typed {
            fail(413, &format!("JSON request exceeds {limit} bytes"))
        } else {
            fail(400, INVALID)
        }
    };
    let expect = req.headers().contains_key("expect");
    let body = req.body_mut();
    if body.size_hint().lower() > limit as u64 {
        if !expect {
            discard(body, deadline).await;
        }
        return Err(too_large());
    }
    timeout_at(deadline, async {
        let mut buf = zeroize::Zeroizing::new(Vec::new());
        while let Some(frame) = body.frame().await {
            if let Ok(data) = frame.map_err(|_| fail(400, INVALID))?.into_data() {
                if data.len() > limit - buf.len() {
                    discard(body, deadline).await;
                    return Err(too_large());
                }
                buf.extend_from_slice(&data)
            }
        }
        std::str::from_utf8(&buf).map_err(|_| fail(400, "JSON request must be valid UTF-8"))?;
        Ok(buf)
    })
    .await
    .map_err(|_| fail(408, "request body timed out"))?
}
