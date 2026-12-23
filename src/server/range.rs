use httpdate::{fmt_http_date, parse_http_date};
use hyper::HeaderMap;
use std::time::SystemTime;
pub struct Range {
    pub status: u16,
    pub offset: u64,
    pub length: u64,
    pub headers: HeaderMap,
}
pub fn select(headers: &HeaderMap, size: u64, modified: SystemTime) -> Range {
    let mut r = Range {
        status: 200,
        offset: 0,
        length: size,
        headers: HeaderMap::new(),
    };
    // httpdate only accepts UTC years 1970 through 9999.
    let time = modified
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .filter(|d| d.as_secs() < 253_402_300_800)
        .map(|d| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(d.as_secs()));
    if let Some(t) = time {
        r.headers.insert(
            "last-modified",
            fmt_http_date(t).parse().expect("ASCII HTTP date"),
        );
    }
    let get = |key: &str| headers.get(key).and_then(|v| v.to_str().ok());
    if get("if-modified-since")
        .and_then(|s| parse_http_date(s).ok())
        .zip(time)
        .is_some_and(|(since, modified)| modified <= since)
    {
        r.status = 304;
        r.length = 0;
        return r;
    }
    r.headers.insert(
        "accept-ranges",
        hyper::header::HeaderValue::from_static("bytes"),
    );
    if let Some(s) = get("range").filter(|_| {
        get("if-range").is_none_or(|v| parse_http_date(v).is_ok_and(|t| Some(t) == time))
    }) {
        match parse(s, size) {
            Some((lo, hi)) if hi > lo => {
                r.status = 206;
                r.offset = lo;
                r.length = hi - lo;
                r.headers.insert(
                    "content-range",
                    format!("bytes {lo}-{}/{size}", hi - 1)
                        .parse()
                        .expect("numeric byte range"),
                );
            }
            _ if size == 0 => {}
            _ => {
                r.status = 416;
                r.length = 0;
                r.headers.insert(
                    "content-range",
                    format!("bytes */{size}")
                        .parse()
                        .expect("numeric byte range"),
                );
            }
        }
    }
    r.headers.insert("content-length", r.length.into());
    r
}
fn parse(s: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = s.strip_prefix("bytes=")?.trim().split_once('-')?;
    if a.is_empty() {
        return Some((size.saturating_sub(b.parse().ok()?), size));
    }
    let lo = a.parse().ok()?;
    let hi = if b.is_empty() {
        size
    } else {
        b.parse::<u64>().ok()?.saturating_add(1).min(size)
    };
    Some((lo, hi))
}
#[test]
fn ranges() {
    let mut h = HeaderMap::new();
    let t = SystemTime::now();
    for (s, status, start, len) in [
        ("bytes=2-4", 206, 2, 3),
        ("bytes=-4", 206, 6, 4),
        ("bytes=10-", 416, 0, 0),
    ] {
        h.insert("range", s.parse().unwrap());
        let r = select(&h, 10, t);
        assert_eq!((r.status, r.offset, r.length), (status, start, len))
    }
}

#[test]
fn pre_epoch_file_still_supports_ranges() {
    let modified = SystemTime::UNIX_EPOCH - std::time::Duration::from_secs(1);
    let mut headers = HeaderMap::new();
    headers.insert("range", "bytes=1-2".parse().unwrap());
    let r = select(&headers, 4, modified);
    assert_eq!((r.status, r.offset, r.length), (206, 1, 2));
    assert!(!r.headers.contains_key("last-modified"));
    headers.insert("if-range", "Thu, 01 Jan 1970 00:00:00 GMT".parse().unwrap());
    assert_eq!(select(&headers, 4, modified).status, 200);
}
