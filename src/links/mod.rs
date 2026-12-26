use crate::{qrcode, safehttp};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;
type Result<T> = std::result::Result<T, &'static str>;
const ALPHABET: &[u8] = b"FcwAPNKTMug3GV5Lj7EJnHpWsx4tb8haYeviqBz6rkCy12mUSDQX9RdoZf";
const HIGH: i64 = 1 << 51;
const XOR: i64 = 23442827791579;
const BAD: &str = "invalid Bilibili ID";
fn swap(b: &mut [u8]) {
    b.swap(3, 9);
    b.swap(4, 7)
}
pub fn av_to_bv(id: i64) -> Result<String> {
    if !(1..HIGH).contains(&id) {
        return Err(BAD);
    }
    let mut b = *b"BV1000000000";
    let mut n = (id | HIGH) ^ XOR;
    for c in b[3..].iter_mut().rev() {
        *c = ALPHABET[(n % 58) as usize];
        n /= 58
    }
    swap(&mut b);
    String::from_utf8(b.into()).map_err(|_| BAD)
}
pub fn bv_to_av(id: &str) -> Result<i64> {
    if id.len() != 12 || !id.starts_with("BV1") {
        return Err(BAD);
    }
    let mut b = id.as_bytes().to_vec();
    swap(&mut b);
    let mut n = 0;
    for c in &b[3..] {
        n = n * 58 + ALPHABET.iter().position(|v| v == c).ok_or(BAD)? as i64;
    }
    n = (n & (HIGH - 1)) ^ XOR;
    if av_to_bv(n)? != id {
        return Err(BAD);
    }
    Ok(n)
}
static BILI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(BV1[A-Za-z0-9]{9}|[aA][vV][0-9]+)$").expect("valid static regex")
});
pub fn extract(s: &str) -> String {
    static SHARE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)https?://[^[:space:]<>"'【】《》。，、！？；：‘’“”\p{Z}]+"#)
            .expect("valid static regex")
    });
    let Some(m) = SHARE.find(s) else {
        return if episode(s.trim()) {
            format!("https://www.bilibili.com/bangumi/play/{}", s.trim())
        } else if BILI.is_match(s.trim()) {
            format!("https://www.bilibili.com/video/{}", s.trim())
        } else {
            String::new()
        };
    };
    if s.trim() == m.as_str() && m.as_str().contains(['?', '#']) {
        return m.as_str().into();
    }
    let mut raw = m.as_str().trim_end_matches(['.', ',', ';', '！', '）']);
    for (l, r) in [('(', ')'), ('[', ']'), ('{', '}')] {
        let extra = raw
            .matches(r)
            .count()
            .saturating_sub(raw.matches(l).count());
        for _ in 0..extra {
            if let Some(v) = raw.strip_suffix(r) {
                raw = v
            } else {
                break;
            }
        }
    }
    raw.into()
}
const HOSTS: &[(&str, &str)] = &[
    ("bilibili.com", "Bilibili"),
    ("b23.tv", "Bilibili"),
    ("youtube.com", "YouTube"),
    ("youtu.be", "YouTube"),
    ("youtube-nocookie.com", "YouTube"),
    ("douyin.com", "Douyin"),
    ("tiktok.com", "TikTok"),
    ("twitter.com", "X"),
    ("x.com", "X"),
    ("github.com", "GitHub"),
    ("reddit.com", "Reddit"),
    ("redd.it", "Reddit"),
    ("arxiv.org", "arXiv"),
    ("doi.org", "DOI"),
    ("xiaohongshu.com", "Xiaohongshu"),
    ("spotify.com", "Spotify"),
    ("music.163.com", "NetEase Cloud Music"),
    ("xhslink.com", "Xiaohongshu"),
];
fn tracking(p: &str) -> &str {
    match p {
        "Bilibili" => {
            "spm_id_from share_source share_medium share_plat share_session_id vd_source buvid"
        }
        "YouTube" => "si feature",
        "X" => "s",
        "Spotify" => "si",
        "TikTok" => "_r _t share_app_id",
        "Douyin" => "share_app_id share_iid share_link_id",
        "Reddit" => "share_id",
        "Xiaohongshu" => "xsec_source app_platform app_version",
        _ => "",
    }
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
fn episode(s: &str) -> bool {
    s.strip_prefix("ep")
        .or_else(|| s.strip_prefix("ss"))
        .is_some_and(digits)
}
fn key(part: &str) -> String {
    let name = part.split('=').next().unwrap_or_default();
    percent_encoding::percent_decode_str(name)
        .decode_utf8_lossy()
        .into_owned()
}
fn signed(k: &str) -> bool {
    k.starts_with("x-amz-")
        || k.starts_with("x-goog-")
        || matches!(
            k,
            "signature"
                | "sig"
                | "sign"
                | "x-signature"
                | "token"
                | "access_token"
                | "expires"
                | "policy"
                | "key-pair-id"
                | "w_rid"
                | "xsec_token"
                | "auth_key"
                | "hmac"
                | "sparams"
                | "lsig"
                | "wssecret"
                | "wstime"
                | "hdnts"
                | "hdnea"
        )
}
// Decode keys only. Keep the original order, duplicates, escapes and empty values.
fn clean(raw: &str, platform: &str) -> (String, Vec<String>, Vec<String>) {
    let (main, fragment) = raw
        .split_once('#')
        .map_or((raw, None), |(a, b)| (a, Some(b)));
    let (base, query) = main
        .split_once('?')
        .map_or((main, None), |(a, b)| (a, Some(b)));
    let (anchor, params) = match fragment {
        Some(f) => f
            .split_once('?')
            .map_or((None, Some(f)), |(a, b)| (Some(a), Some(b))),
        None => (None, None),
    };
    let mut removed = vec![];
    let mut output = base.to_owned();
    for (prefix, parts) in [("?", query), ("#", params)] {
        let Some(parts) = parts else { continue };
        let mut keep = vec![];
        for part in parts.split('&') {
            let name = key(part);
            let k = name.to_ascii_lowercase();
            if signed(&k) {
                return (
                    raw.into(),
                    vec![],
                    vec!["Possibly signed URL. Query preserved.".into()],
                );
            }
            // A bare fragment such as #utm_notes can be a section heading.
            let parameter = prefix == "?" || anchor.is_some() || part.contains('=');
            if parameter
                && (k.starts_with("utm_")
                    || "fbclid gclid dclid msclkid mc_cid mc_eid ttclid twclid gbraid wbraid"
                        .split_whitespace()
                        .chain(tracking(platform).split_whitespace())
                        .any(|a| a == k))
            {
                removed.push(name);
            } else {
                keep.push(part)
            }
        }
        let route = anchor.filter(|_| prefix == "#");
        if keep.is_empty() && route.is_none_or(str::is_empty) {
            continue;
        }
        output.push_str(prefix);
        if let Some(route) = route {
            output.push_str(route);
            if !keep.is_empty() {
                output.push('?')
            }
        }
        output.push_str(&keep.join("&"));
    }
    (output, removed, vec![])
}
/// Clean a shared link offline using the same rules as the Links workspace.
pub fn clean_url(input: &str) -> Result<Value> {
    parse(input, "")
}

pub fn parse(input: &str, qr: &str) -> Result<Value> {
    let raw = extract(input);
    let u = safehttp::parse(&raw)?;
    let h = u
        .host_str()
        .ok_or("missing URL host")?
        .trim_end_matches('.');
    let platform = HOSTS
        .iter()
        .find(|(d, _)| h == *d || h.strip_suffix(d).is_some_and(|s| s.ends_with('.')))
        .map_or("Web", |t| t.1);
    let (cleaned, removed, warnings) = clean(&raw, platform);
    let mut r = json!({"original":raw,"cleaned":cleaned,"removed_params":removed,"warnings":warnings,"platform":platform});
    let path = u.path().trim_matches('/');
    let parts = path.split('/').collect::<Vec<_>>();
    let p = parts.as_slice();
    let query = |k: &str| {
        u.query_pairs()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default()
    };
    let slug = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    };
    let mut id = String::new();
    let mut canonical = match (platform, h, p) {
        ("Bilibili", "b23.tv", [code, ..])
        | ("TikTok", "vm.tiktok.com" | "vt.tiktok.com", [code, ..])
        | ("Douyin", "v.douyin.com", [code, ..])
        | ("Xiaohongshu", "xhslink.com", [.., code])
            if slug(code) =>
        {
            r["short_code"] = json!(code);
            r["hint"] = json!("Inspect online to resolve the destination.");
            cleaned.clone()
        }
        ("Bilibili", _, ["bangumi", "play", v, ..]) if episode(v) => {
            id = v.to_string();
            format!("https://www.bilibili.com/bangumi/play/{id}")
        }
        ("Bilibili", _, ["video", v, ..]) => {
            if !BILI.is_match(v) {
                return Err(BAD);
            }
            let av = if v.starts_with("BV") {
                bv_to_av(v)?
            } else {
                v[2..].parse().map_err(|_| BAD)?
            };
            id = av_to_bv(av)?;
            r["bv"] = json!(id);
            r["av"] = json!(av);
            format!("https://www.bilibili.com/video/{id}")
        }
        ("YouTube", _, _) => {
            let v = match p {
                _ if h == "youtu.be" => p[0].into(),
                ["watch", ..] => query("v"),
                ["shorts" | "embed" | "live", v, ..] => v.to_string(),
                _ => String::new(),
            };
            if v.len() == 11
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            {
                id = v;
                r["thumbnail"] = json!(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));
                format!("https://www.youtube.com/watch?v={id}")
            } else {
                String::new()
            }
        }
        ("Douyin", _, _) => {
            let (kind, v) = match p {
                [kind @ ("video" | "note"), v, ..] => (*kind, v.to_string()),
                _ => ("video", query("modal_id")),
            };
            if digits(&v) {
                id = v;
                format!("https://www.douyin.com/{kind}/{id}")
            } else {
                String::new()
            }
        }
        (
            "Xiaohongshu",
            _,
            ["explore", v, ..] | ["discovery", "item", v, ..] | ["discovery", v],
        ) if slug(v) => {
            id = v.to_string();
            format!("https://www.xiaohongshu.com/explore/{id}")
        }
        (
            "Spotify",
            _,
            [kind @ ("track" | "album" | "playlist" | "artist" | "episode" | "show"), v, ..],
        ) if slug(v) => {
            id = v.to_string();
            format!("https://open.spotify.com/{kind}/{id}")
        }
        ("NetEase Cloud Music", _, _) => {
            let route = u
                .fragment()
                .and_then(|f| f.strip_prefix('/'))
                .and_then(|f| f.split_once('?'));
            let (kind, v) = route.map_or_else(
                || (path, query("id")),
                |(kind, q)| {
                    (
                        kind,
                        url::form_urlencoded::parse(q.as_bytes())
                            .find(|(k, _)| k == "id")
                            .map(|(_, v)| v.into_owned())
                            .unwrap_or_default(),
                    )
                },
            );
            if matches!(kind, "song" | "album" | "playlist" | "artist" | "mv") && digits(&v) {
                id = v;
                format!("https://music.163.com/{kind}?id={id}")
            } else {
                String::new()
            }
        }
        ("TikTok", _, [user, "video", v, ..]) if user.starts_with('@') && digits(v) => {
            id = v.to_string();
            format!("https://www.tiktok.com/{user}/video/{id}")
        }
        ("X", _, ["i", "web", "status", v, ..]) if digits(v) => {
            id = v.to_string();
            format!("https://x.com/i/status/{id}")
        }
        ("X", _, [user, "status", v, ..]) if digits(v) && slug(user) => {
            id = v.to_string();
            format!("https://x.com/{user}/status/{id}")
        }
        ("GitHub", _, _) if p.len() >= 2 && h == "github.com" => {
            id = format!("{}/{}", p[0], p[1].strip_suffix(".git").unwrap_or(p[1]));
            let mut v = safehttp::parse(&cleaned)?;
            let _ = v.set_scheme("https");
            let s = v.path().strip_suffix('/').unwrap_or(v.path());
            let s = if p.len() == 2 {
                s.strip_suffix(".git").unwrap_or(s)
            } else {
                s
            }
            .to_owned();
            v.set_path(&s);
            v.into()
        }
        ("Reddit", _, _) if h == "redd.it" && slug(p[0]) => {
            id = p[0].into();
            format!("https://www.reddit.com/comments/{id}")
        }
        ("Reddit", _, _) if format!("/{path}").contains("/comments/") => {
            if let Some(pair) = p.windows(2).find(|pair| pair[0] == "comments") {
                id = pair[1].into()
            }
            format!("https://www.reddit.com/{path}")
        }
        ("arXiv", _, ["pdf" | "abs", _, ..]) => {
            let s = p[1..].join("/");
            id = s.strip_suffix(".pdf").unwrap_or(&s).to_owned();
            format!("https://arxiv.org/abs/{id}")
        }
        ("DOI", _, _) if path.starts_with("10.") && p.len() > 1 => {
            id = path.to_owned();
            format!("https://doi.org/{path}")
        }
        _ => String::new(),
    };
    if !warnings.is_empty() {
        canonical = raw.clone();
    } else if !canonical.is_empty()
        && !id.is_empty()
        && matches!(
            platform,
            "YouTube"
                | "Bilibili"
                | "X"
                | "Douyin"
                | "TikTok"
                | "Xiaohongshu"
                | "Spotify"
                | "Reddit"
        )
    {
        let (main, fragment) = cleaned.split_at(cleaned.find('#').unwrap_or(cleaned.len()));
        if let Some((_, q)) = main.split_once('?') {
            for part in q.split('&') {
                if matches!(
                    key(part).to_ascii_lowercase().as_str(),
                    "p" | "t" | "list" | "index" | "start" | "end"
                ) {
                    canonical.push(if canonical.contains('?') { '&' } else { '?' });
                    canonical.push_str(part);
                }
            }
        }
        canonical.push_str(fragment);
    }
    if !canonical.is_empty() {
        r["canonical"] = json!(canonical)
    }
    if !id.is_empty() {
        r["content_id"] = json!(id);
        if matches!(platform, "YouTube" | "Bilibili" | "Douyin" | "TikTok" | "X") {
            r["video_id"] = json!(id)
        }
    }
    if let Some((before, _)) = input.split_once(&raw) {
        let title = before.trim_matches(|c: char| c.is_whitespace() || "【】《》-:：".contains(c));
        if !title.is_empty() {
            r["title"] = json!(truncate(title))
        }
    }
    if !qr.is_empty() {
        let target = match qr {
            "cleaned" => cleaned,
            "original" => raw,
            _ => return Err("choose original or cleaned"),
        };
        r["qr"] = json!(qrcode::image(&target).map_err(|_| "URL exceeds QR capacity")?)
    }
    Ok(r)
}
fn truncate(s: &str) -> &str {
    &s[..s.floor_char_boundary(4096)]
}
fn metadata(s: &str) -> Value {
    static TAGS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?is)<!--.*?(?:-->|\z)|<script\b.*?(?:</script\s*>|\z)|<title\b[^<>]*>([^<]*)|<(meta|link)\b((?:[^<>"']|"[^"<]*"|'[^'<]*')*)>"#).expect("valid static regex")
    });
    static ATTR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)([a-z_:][-a-z0-9_:.]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#)
            .expect("valid static regex")
    });
    let mut out = json!({"title":"","og:title":"","og:description":"","og:site_name":"","og:image":"","canonical":""});
    let field = |s: &str| {
        let decoded = html_escape::decode_html_entities(s);
        let normalized = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
        json!(truncate(&normalized))
    };
    for t in TAGS.captures_iter(s) {
        if let Some(title) = t.get(1) {
            if out["title"] == "" {
                out["title"] = field(title.as_str())
            }
        }
        let Some(attrs) = t.get(3) else { continue };
        let mut a = std::collections::HashMap::new();
        for v in ATTR.captures_iter(attrs.as_str()) {
            if let Some(value) = (2..=4).find_map(|i| v.get(i)) {
                a.entry(v[1].to_ascii_lowercase()).or_insert(value.as_str());
            }
        }
        let get = |k: &str| a.get(k).copied().unwrap_or("");
        if t[2].eq_ignore_ascii_case("link") {
            if get("rel")
                .split_ascii_whitespace()
                .any(|r| r.eq_ignore_ascii_case("canonical"))
                && out["canonical"] == ""
            {
                out["canonical"] = field(get("href"))
            }
        } else {
            let key = if get("property").is_empty() {
                get("name")
            } else {
                get("property")
            }
            .trim()
            .to_ascii_lowercase();
            if matches!(
                key.as_str(),
                "og:title"
                    | "og:site_name"
                    | "og:description"
                    | "og:image"
                    | "og:url"
                    | "og:type"
                    | "og:video"
                    | "twitter:title"
                    | "twitter:description"
                    | "twitter:image"
                    | "twitter:card"
                    | "twitter:site"
                    | "description"
            ) && out[&key].as_str().is_none_or(str::is_empty)
            {
                out[key] = field(get("content"))
            }
        }
    }
    for key in ["og:title", "twitter:title", "title"] {
        if out[key].as_str().is_some_and(|s| !s.is_empty()) {
            out["display_title"] = out[key].clone();
            break;
        }
    }
    out
}
pub async fn inspect(raw: &str) -> Result<Value> {
    let (mut m, b) = safehttp::fetch(raw, 1 << 20, |_| Ok(Vec::new())).await?;
    for s in m
        .redirects
        .iter_mut()
        .chain([&mut m.final_url, &mut m.content_type])
    {
        s.truncate(s.floor_char_boundary(4096))
    }
    let mut out = metadata(&String::from_utf8_lossy(&b));
    if let (Value::Object(out), Value::Object(fields)) = (&mut out, json!(m)) {
        out.extend(fields);
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn platforms() {
        for (input, expected) in [
            ("av170001", "https://www.bilibili.com/video/BV17x411w7KC"),
            (
                "【视频】https://www.bilibili.com/video/BV17x411w7KC?spm_id_from=a。",
                "https://www.bilibili.com/video/BV17x411w7KC",
            ),
            (
                "https://youtu.be/dQw4w9WgXcQ?si=a",
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            ),
            (
                "https://youtube.com/shorts/dQw4w9WgXcQ",
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            ),
            (
                "https://youtube.com/embed/dQw4w9WgXcQ",
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            ),
            (
                "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            ),
            (
                "https://douyin.com/video/123",
                "https://www.douyin.com/video/123",
            ),
            (
                "https://tiktok.com/@u/video/123",
                "https://www.tiktok.com/@u/video/123",
            ),
            (
                "https://twitter.com/u/status/123/photo/1",
                "https://x.com/u/status/123",
            ),
            ("http://github.com/a/b.git", "https://github.com/a/b"),
            ("https://redd.it/abc", "https://www.reddit.com/comments/abc"),
            (
                "https://arxiv.org/pdf/2301.01234.pdf",
                "https://arxiv.org/abs/2301.01234",
            ),
            (
                "https://dx.doi.org/10.1000/example",
                "https://doi.org/10.1000/example",
            ),
        ] {
            assert_eq!(
                parse(input, "").expect("platforms fixture")["canonical"],
                expected
            )
        }
        for n in [1, 170001, HIGH - 1, 123456789012345] {
            assert_eq!(
                bv_to_av(&av_to_bv(n).expect("platforms fixture")).expect("platforms fixture"),
                n
            )
        }
        let r = parse(
            "https://youtu.be/dQw4w9WgXcQ?si=1&x=%2f&utm_campaign=z&x=+#frag",
            "cleaned",
        )
        .expect("platforms fixture");
        assert_eq!(r["cleaned"], "https://youtu.be/dQw4w9WgXcQ?x=%2f&x=+#frag");
        let r = parse(
            "https://youtube.com.evil.org/?si=3&utm_x=a&X-Amz-Signature=x",
            "",
        )
        .expect("platforms fixture");
        assert_eq!(r["original"], r["cleaned"]);
        assert_eq!(r["platform"], "Web");
    }
    #[test]
    fn extract_metadata() {
        let m=metadata("<script><title>ignored</title></script><!--<title>skip</title>--><TITLE>A &amp; B</TITLE><meta content='A > B' property='og:title'><META name=og:site_name content=x><link href='/hello' rel='canonical'>");
        assert_eq!(m["title"], "A & B");
        assert_eq!(m["og:title"], "A > B");
        assert_eq!(m["canonical"], "/hello");
        assert_eq!(m["og:site_name"], "x");
    }
    #[test]
    fn resilient_cards() {
        let m = metadata(
            r#"<title>  Broken &amp; title
        <meta property='og:title' content='unterminated>
        <META CONTENT="" PROPERTY=og:title>
        <meta content='中文 &#x1F680; &#233; &quot;&apos;&lt;&gt;' property=OG:TITLE>
        <meta property="og:title" content=conflict>
        <meta content=summary name=twitter:card>
        <meta name=twitter:title content="fallback">
        <meta content='a &amp; b' property='og:description'>
        <link href=/x?a=1&amp;b=2 rel='alternate CANONICAL'>"#,
        );
        assert_eq!(m["title"], "Broken & title");
        assert_eq!(m["display_title"], "中文 🚀 é \"'<>");
        assert_eq!(m["twitter:title"], "fallback");
        assert_eq!(m["twitter:card"], "summary");
        assert_eq!(m["og:description"], "a & b");
        assert_eq!(m["canonical"], "/x?a=1&b=2");
        assert_eq!(
            metadata("<title>Page</title><meta name=twitter:title content=Card>")["display_title"],
            "Card"
        );
    }
}
