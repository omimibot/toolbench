use http_body_util::BodyExt;
use hyper::body::Incoming;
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
pub async fn read(body: Incoming, deadline: Instant) -> Option<Value> {
    limited(body, deadline, LIMIT).await
}
pub async fn limited(body: Incoming, deadline: Instant, limit: usize) -> Option<Value> {
    decode(&bytes(body, deadline, limit).await?)
}
pub async fn bytes(
    mut body: Incoming,
    deadline: Instant,
    limit: usize,
) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    timeout_at(deadline, async {
        let mut buf = zeroize::Zeroizing::new(Vec::new());
        while let Some(frame) = body.frame().await {
            if let Ok(data) = frame.ok()?.into_data() {
                if data.len() > limit - buf.len() {
                    return None;
                }
                buf.extend_from_slice(&data)
            }
        }
        Some(buf)
    })
    .await
    .ok()
    .flatten()
}
