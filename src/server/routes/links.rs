use super::*;
use crate::{links, media};
use serde::Deserialize;
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Parse {
    input: String,
    qr: String,
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Target {
    url: String,
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Cancel {
    id: String,
}
fn decode<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, &'static str> {
    serde_json::from_value(v).map_err(|_| json::INVALID)
}
impl App {
    pub(super) async fn link_route(&self, path: &str, data: Value) -> Result<Value, &'static str> {
        match path {
            "parse" => {
                let q: Parse = decode(data)?;
                spawn_blocking(move || links::parse(&q.input, &q.qr))
                    .await
                    .map_err(|_| "internal server error")?
            }
            "inspect" | "media/probe" => {
                let q: Target = decode(data)?;
                let _slot = self.link_slots.try_acquire().map_err(|_| "busy")?;
                if path == "inspect" {
                    links::inspect(&q.url).await
                } else {
                    media::probe(&q.url).await
                }
            }
            "media/download" => self.media.start(decode(data)?).await,
            "media/transcode" => self.media.transcode(decode(data)?).await,
            "media/cancel" => self.media.cancel(&decode::<Cancel>(data)?.id),
            "media/status" => Ok(self.media.status().await),
            _ => unreachable!(),
        }
    }
}
