use super::response::*;
use hyper::{header::HeaderValue, Request};
use subtle::ConstantTimeEq;

pub const CSP:&str="default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; frame-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; worker-src 'self'";
pub fn secure(mut r: Reply) -> Reply {
    for (name, value) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("content-security-policy", CSP),
    ] {
        r.headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    r
}
pub fn reject<B>(req: &Request<B>, host: &str, token: &str) -> Option<Reply> {
    let h = req.headers();
    let single = |name: &str| {
        let mut values = h.get_all(name).iter();
        let first = values.next()?;
        values.next().is_none().then_some(first.as_bytes())
    };
    if single("host") != Some(host.as_bytes())
        || req.uri().authority().is_some_and(|a| a.as_str() != host)
        || h.contains_key("origin") && single("origin") != Some(format!("http://{host}").as_bytes())
        || h.get_all("sec-fetch-site")
            .iter()
            .any(|v| v == "cross-site")
    {
        return Some(fail(403, "invalid host or origin"));
    }
    let path = req.uri().path();
    if path.starts_with("/api/")
        && (token.is_empty()
            || !single("x-toolbench-token").is_some_and(|v| bool::from(token.as_bytes().ct_eq(v))))
    {
        return Some(fail(403, "invalid token"));
    }
    if path.contains(['\\', '%'])
        || path != "/"
            && path
                .split('/')
                .skip(1)
                .any(|part| matches!(part, "" | "." | ".."))
    {
        return Some(missing());
    }
    None
}
