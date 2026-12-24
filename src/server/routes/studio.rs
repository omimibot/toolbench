use super::*;
use crate::{
    convert::{self, err, Result},
    pdf, pin,
};
use data_encoding::BASE64;
use http_body_util::{BodyExt, StreamBody};
use hyper::body::{Bytes, Frame};
use serde::de::{DeserializeOwned, SeqAccess, Visitor};
use serde_json::{json, value::RawValue};
use std::{collections::BTreeMap, io::Read};

const BAD: &str = "invalid or oversized Studio request";
impl App {
    pub(in crate::server) async fn studio(
        &self,
        req: Request<Incoming>,
        deadline: Instant,
    ) -> Reply {
        let path = req.uri().path()[5..].to_owned();
        let limit = match path.as_str() {
            "pin/capabilities" => 0,
            "convert/image" | "convert/palette" | "convert/favicon" | "pin/native" => 22,
            "convert/pdf" | "convert/gif" => 90,
            "convert/pdf-inspect" => 44,
            "convert/text-pdf" => 2,
            "convert/data" => 6,
            _ => return missing(),
        };
        if limit == 0 {
            if !matches!(*req.method(), Method::GET | Method::HEAD) {
                return method("GET, HEAD");
            }
            return spawn_blocking(|| {
                let (native, message) = pin::capabilities();
                json(200, json!({ "native":native,"message":message }))
            })
            .await
            .unwrap_or_else(|_| internal());
        }
        if req.method() != Method::POST {
            return method("POST");
        }
        let permit = if limit == 6 {
            None
        } else {
            let Ok(p) = self.studio.clone().try_acquire_owned() else {
                return fail(429, "Studio is busy");
            };
            Some(p)
        };
        let invalid = if limit == 6 { json::INVALID } else { BAD };
        let Some(b) = json::bytes(req.into_body(), deadline, limit << 20).await else {
            return fail(400, invalid);
        };
        spawn_blocking(move || {
            let _permit = permit;
            run(&path, &b).unwrap_or_else(|e| fail(400, if e == BAD { invalid } else { &e }))
        })
        .await
        .unwrap_or_else(|_| internal())
    }
}
pub(super) fn method(allow: &'static str) -> Reply {
    let mut r = send(405, "text/plain; charset=utf-8", "Method Not Allowed\n");
    r.headers_mut()
        .insert("allow", hyper::header::HeaderValue::from_static(allow));
    r
}
fn attachment(mime: &str, name: &'static str, b: Vec<u8>) -> Reply {
    let mut r = send(200, mime, b);
    r.headers_mut().insert(
        "content-disposition",
        format!("attachment; filename=\"{name}\"")
            .parse()
            .expect("static attachment filename"),
    );
    r
}
fn image_response(prefix: String, f: &str, b: Vec<u8>) -> Reply {
    // Encode whole triples so each field can be streamed independently.
    let start = format!("{{{prefix}\"data_url\":\"data:image/{f};base64,");
    let b = Bytes::from(b);
    let chunks = move |data: Bytes| {
        (0..data.len())
            .step_by(49152)
            .map(move |i| Bytes::from(BASE64.encode(&data[i..(i + 49152).min(data.len())])))
    };
    let parts = std::iter::once(Bytes::from(start))
        .chain(chunks(b.clone()))
        .chain([Bytes::from_static(b"\",\"base64\":\"")])
        .chain(chunks(b))
        .chain([Bytes::from_static(b"\"}")]);
    let body = StreamBody::new(futures_util::stream::iter(
        parts.map(|v| Ok(Frame::data(v))),
    ));
    hyper::Response::builder()
        .header("Content-Type", "application/json")
        .body(body.boxed())
        .expect("static JSON response headers")
}
fn binary(s: &str) -> Result<Vec<u8>> {
    BASE64
        .decode(s.replace(['\r', '\n'], "").as_bytes())
        .map_err(|_| BAD.into())
}
#[derive(Default)]
struct Images(Vec<Vec<u8>>);
impl<'de> serde::Deserialize<'de> for Images {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct List;
        impl<'de> Visitor<'de> for List {
            type Value = Images;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("image array")
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Images, A::Error> {
                use serde::de::Error;
                let mut out = vec![];
                let mut total = 0;
                while let Some(s) = seq.next_element::<String>()? {
                    let b = binary(&s).map_err(A::Error::custom)?;
                    total += b.len();
                    if out.len() >= 50 || b.is_empty() || b.len() > convert::MAX || total > 64 << 20
                    {
                        return Err(A::Error::custom(BAD));
                    }
                    out.push(b)
                }
                Ok(Images(out))
            }
        }
        d.deserialize_seq(List)
    }
}
struct Fields<'a>(BTreeMap<String, &'a RawValue>);
impl Fields<'_> {
    fn take<T: DeserializeOwned>(&mut self, k: &str, default: T) -> Result<T> {
        match self.0.remove(k) {
            Some(v) if v.get() != "null" || matches!(k, "frames" | "images") => {
                serde_json::from_str(v.get()).map_err(|_| BAD.into())
            }
            _ => Ok(default),
        }
    }
    fn rest<T: DeserializeOwned>(self) -> Result<T> {
        serde_json::from_value(serde_json::to_value(self.0).map_err(err)?).map_err(|_| BAD.into())
    }
    fn end(self) -> Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(BAD.into())
        }
    }
}
fn run(path: &str, b: &[u8]) -> Result<Reply> {
    let raw: BTreeMap<String, &RawValue> = serde_json::from_slice(b).map_err(|_| BAD)?;
    let mut q = Fields(
        raw.into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect(),
    );
    Ok(match path {
        "convert/data" => {
            let from = q.take("from", String::new())?;
            let to = q.take("to", String::new())?;
            let input = q.take("input", String::new())?;
            q.end()?;
            json(
                200,
                json!({"output":convert::data::convert(&from,&to,&input)?}),
            )
        }
        "convert/text-pdf" => {
            attachment("application/pdf", "document.pdf", pdf::text_pdf(q.rest()?)?)
        }
        "convert/pdf" => {
            let images = q.take("images", Images::default())?;
            attachment(
                "application/pdf",
                "studio.pdf",
                pdf::stitch(&images.0, q.rest()?)?,
            )
        }
        "convert/gif" => {
            let b = convert::animated(
                &q.take("frames", Images::default())?.0,
                q.take("delay_ms", 250)?,
                q.take("loop_count", 0)?,
                q.take("max_width", 640)?,
                q.take("max_height", 640)?,
            )?;
            q.end()?;
            image_response(String::new(), "gif", b)
        }
        "convert/pdf-inspect" => {
            let path = q.take("path", String::new())?;
            let data = q.take("data", None::<String>)?;
            q.end()?;
            let b = if path.is_empty() {
                binary(&data.unwrap_or_default())?
            } else {
                if data.is_some()
                    || !std::fs::metadata(&path)
                        .is_ok_and(|m| m.is_file() && m.len() <= pdf::MAX_INSPECT as u64)
                {
                    return Err("expected one regular PDF up to 32 MiB".into());
                }
                let mut b = vec![];
                std::fs::File::open(path)
                    .map_err(err)?
                    .take(pdf::MAX_INSPECT as u64 + 1)
                    .read_to_end(&mut b)
                    .map_err(err)?;
                b
            };
            json(200, pdf::inspect(&b)?)
        }
        "convert/palette" | "convert/favicon" => {
            let b = binary(&q.take("image", String::new())?)?;
            q.end()?;
            let m = convert::decode(&b, &Default::default())?;
            if path.ends_with("palette") {
                json(200, convert::palette(&m)?)
            } else {
                attachment("application/zip", "favicon.zip", convert::favicon(&m)?)
            }
        }
        _ => {
            let b = binary(&q.take("image", String::new())?)?;
            let f = q.take("format", String::new())?;
            let quality = q.take("quality", 90)?;
            let opacity = q.take("opacity", 100)?;
            let zoom = if path == "pin/native" {
                q.take("zoom", 100)?
            } else {
                100
            };
            q.take("strip_metadata", false)?;
            let m = convert::decode(&b, &q.rest()?)?;
            if path == "pin/native" {
                pin::launch_zoomed(&m, opacity, "Toolbench", zoom)?;
                json(200, json!({"started":true}))
            } else {
                let out = convert::encode(&m, &f, quality)?;
                image_response(
                    format!(
                        "\"width\":{},\"height\":{},\"byte_delta\":{},",
                        m.width(),
                        m.height(),
                        out.len() as i64 - b.len() as i64
                    ),
                    &f,
                    out,
                )
            }
        }
    })
}
