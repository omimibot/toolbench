use super::*;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
pub(super) fn run(path: &str, q: &Query) -> Result<Value> {
    let input = q.s("input");
    if path == "analyze/entities" {
        ensure!(input.len() <= 512 << 10, "entity input exceeds 512 KiB");
    } else {
        ensure!(
            input.len() <= 8192,
            "address, mode or user agent exceeds 8192 bytes"
        );
    }
    let s = input.trim();
    match path {
        "system/mac" => mac(q, s),
        "system/chmod" => chmod(q, s),
        "dev/cidr" => cidr(q, s),
        "system/ip-convert" => ip(s),
        "analyze/ua" => ua(s),
        "analyze/entities" => entities(q.s("input")),
        _ => bail!("unknown tool"),
    }
}
fn scope(a: IpAddr, cidr: bool) -> &'static str {
    let a = a.to_canonical();
    if a.is_loopback() {
        return "loopback";
    }
    if a.is_multicast() {
        return "multicast";
    }
    if a.is_unspecified() {
        return if cidr { "special" } else { "unspecified" };
    }
    match a {
        IpAddr::V4(v) if v.is_private() => "private",
        IpAddr::V6(v) if v.is_unique_local() => "private",
        IpAddr::V4(v) if v.is_link_local() => "link-local",
        IpAddr::V6(v) if v.is_unicast_link_local() => "link-local",
        IpAddr::V4(v) if v.to_bits() >> 22 == 0x191 => "CGNAT",
        IpAddr::V4(v) if v.is_broadcast() => {
            if cidr {
                "special"
            } else {
                "reserved"
            }
        }
        _ => "public",
    }
}
fn cidr(q: &Query, s: &str) -> Result<Value> {
    let p = s.parse::<ipnet::IpNet>()?;
    let mut first = p.network();
    let mut last = p.broadcast();
    let bits = if first.is_ipv4() { 32 } else { 128 } - p.prefix_len();
    let total = if bits == 128 {
        "340282366920938463463374607431768211456".to_string()
    } else {
        (1u128 << bits).to_string()
    };
    let mut out = json!({"network":first,"netmask":p.netmask(),"wildcard":p.hostmask(),"scope":scope(p.addr(),true),"total":total,"class":"IPv6"});
    if let (IpAddr::V4(a), IpAddr::V4(b)) = (first, last) {
        out["broadcast"] = json!(b);
        if bits > 1 {
            first = Ipv4Addr::from_bits(a.to_bits() + 1).into();
            last = Ipv4Addr::from_bits(b.to_bits() - 1).into()
        }
        out["class"] = json!(match a.octets()[0] {
            0..=127 => "A",
            128..=191 => "B",
            192..=223 => "C",
            224..=239 => "D",
            _ => "E",
        });
    }
    out["first"] = json!(first);
    out["last"] = json!(last);
    out["usable"] = if first.is_ipv4() && bits > 1 {
        json!(((1u64 << bits) - 2).to_string())
    } else {
        json!(total)
    };
    let other = q.s("other").trim();
    if !other.is_empty() {
        let net = if other.contains('/') {
            other.parse::<ipnet::IpNet>()?
        } else {
            ipnet::IpNet::from(other.parse::<IpAddr>()?)
        };
        out["contains"] = json!(p.contains(&net));
        out["overlap"] = json!(p.contains(&net) || net.contains(&p));
    }
    Ok(out)
}
fn ip(s: &str) -> Result<Value> {
    ensure!(!s.contains('%'), "omit the interface zone");
    let lower = s.to_ascii_lowercase();
    let ip = s
        .parse::<IpAddr>()
        .ok()
        .or_else(|| {
            if let Some(hex) = lower.strip_prefix("0x") {
                if hex.is_empty() || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return None;
                }
                return match hex.len() {
                    1..=8 => u32::from_str_radix(hex, 16)
                        .ok()
                        .map(|n| Ipv4Addr::from_bits(n).into()),
                    32 => u128::from_str_radix(hex, 16)
                        .ok()
                        .map(|n| Ipv6Addr::from_bits(n).into()),
                    _ => None,
                };
            }
            s.parse::<u32>()
                .ok()
                .filter(|_| !s.starts_with('+'))
                .map(|n| Ipv4Addr::from(n).into())
        })
        .ok_or_else(|| anyhow!("enter an IPv4, IPv6, 0x hex or unsigned 32-bit decimal address"))?;
    let v = match ip {
        IpAddr::V4(a) => a.to_ipv6_mapped(),
        IpAddr::V6(v) => v,
    };
    let expanded = v.segments().map(|n| format!("{n:04x}")).join(":");
    let mut out = json!({"canonical":ip,"version":6,"scope":scope(ip,false),"expanded":expanded,"compressed":v});
    if let IpAddr::V4(a) = ip.to_canonical() {
        let n = a.to_bits();
        out["decimal"] = json!(n);
        out["hex"] = json!(format!("0x{n:08x}"));
        out["binary"] = json!(format!("{n:032b}"));
        out["mapped_ipv6"] = json!(v);
        if ip.is_ipv4() {
            let [a, b, c, d] = a.octets();
            out["version"] = json!(4);
            out["ptr"] = json!(format!("{d}.{c}.{b}.{a}.in-addr.arpa"));
            return Ok(out);
        }
    }
    if !out["decimal"].is_number() {
        let n = v.to_bits();
        out["decimal"] = json!(n.to_string());
        out["hex"] = json!(format!("0x{n:032x}"));
        out["binary"] = json!(format!("{n:0128b}"));
    }
    out["ptr"] = json!(
        expanded
            .chars()
            .rev()
            .filter(|c| *c != ':')
            .map(|c| format!("{c}."))
            .collect::<String>()
            + "ip6.arpa"
    );
    Ok(out)
}
fn mac(q: &Query, s: &str) -> Result<Value> {
    let mut b = [0u8; 6];
    match q.s("mode") {
        "generate" => {
            getrandom::fill(&mut b).map_err(|_| anyhow!("random source unavailable"))?;
            b[0] = b[0] & 252 | 2
        }
        "" | "analyze" => {
            let err =
                "expected six hexadecimal bytes in colon, hyphen, Cisco dotted or bare format";
            ensure!(Regex::new(r"(?i)^(?:[a-f0-9]{12}|(?:[a-f0-9]{2}:){5}[a-f0-9]{2}|(?:[a-f0-9]{2}-){5}[a-f0-9]{2}|(?:[a-f0-9]{4}\.){2}[a-f0-9]{4})$")?.is_match(s),"{err}");
            b.copy_from_slice(
                &HEXLOWER_PERMISSIVE.decode(s.replace([':', '-', '.'], "").as_bytes())?,
            )
        }
        _ => bail!("invalid MAC mode"),
    }
    let bare = HEXUPPER.encode(&b);
    let colon = b.map(|v| format!("{v:02X}")).join(":");
    let vendor = match &bare[..6] {
        "001CB3" => "Apple",
        "A4C361" => "Apple",
        "F0D1A9" => "Apple",
        "001122" => "CIMSYS",
        "000C41" => "Cisco",
        "00000C" => "Cisco",
        "001422" => "Dell",
        "F8BC12" => "Dell",
        "001EC9" => "Dell",
        "0242AC" => "Docker",
        "24A160" => "Espressif",
        "24D7EB" => "Espressif",
        "30AEA4" => "Espressif",
        "B4E62D" => "Espressif",
        "18FE34" => "Espressif",
        "F4F5D8" => "Google",
        "001A4B" => "Hewlett Packard",
        "00155D" => "Hyper-V",
        "001B21" => "Intel",
        "001B77" => "Intel",
        "10C595" => "Lenovo",
        "A41194" => "Lenovo",
        "525400" => "QEMU",
        "B827EB" => "Raspberry Pi",
        "DCA632" => "Raspberry Pi",
        "E45F01" => "Raspberry Pi",
        "D83ADD" => "Raspberry Pi",
        "00E04C" => "Realtek",
        "3C5A37" => "Samsung",
        "50C7BF" => "TP-Link",
        "C46E1F" => "TP-Link",
        "24A43C" => "Ubiquiti",
        "F09FC2" => "Ubiquiti",
        "000569" => "VMware",
        "000C29" => "VMware",
        "001C14" => "VMware",
        "005056" => "VMware",
        "080027" => "VirtualBox",
        "00163E" => "Xen",
        _ => "Unknown",
    };
    let eui = [b[0] ^ 2, b[1], b[2], 255, 254, b[3], b[4], b[5]];
    let local = Ipv6Addr::from_bits((0xfe80u128 << 112) | u64::from_be_bytes(eui) as u128);
    Ok(
        json!({"colon":colon,"hyphen":colon.replace(':',"-"),"dot":format!("{}.{}.{}",&bare[..4],&bare[4..8],&bare[8..]),"bare":bare,"oui":colon[..8],"global_unicast":b[0]&3==0 && b!=[0;6],"broadcast":b==[255;6],"vendor":vendor,"multicast":b[0]&1!=0,"local":b[0]&2!=0,"eui64":eui.map(|v|format!("{v:02X}")).join(":"),"link_local":local}),
    )
}
fn mode(s: &str) -> Option<u16> {
    if matches!(s.len(), 3 | 4) && !s.starts_with('+') {
        return u16::from_str_radix(s, 8).ok();
    }
    let s = if s.len() == 10 && b"-dlcbps".contains(&s.as_bytes()[0]) {
        &s[1..]
    } else {
        s
    };
    if s.len() != 9 {
        return None;
    }
    let mut n = 0;
    for (i, c) in s.bytes().enumerate() {
        if c == b'-' {
            continue;
        }
        if i % 3 == 2 && c.to_ascii_lowercase() == b"sst"[i / 3] {
            n |= 0o4000 >> (i / 3);
            if c.is_ascii_uppercase() {
                continue;
            }
        } else if c != b"rwx"[i % 3] {
            return None;
        }
        n |= 0o400 >> i
    }
    Some(n)
}
fn chmod(q: &Query, s: &str) -> Result<Value> {
    let keys="owner_read owner_write owner_execute group_read group_write group_execute other_read other_write other_execute setuid setgid sticky".split_whitespace().enumerate();
    let bit = |i: usize| -> u16 {
        if i < 9 {
            0o400 >> i
        } else {
            0o4000 >> (i - 9)
        }
    };
    let n = if q.0["bits"].is_object() {
        keys.clone()
            .filter(|(_, k)| q.0["bits"][k] == true)
            .map(|(i, _)| bit(i))
            .sum()
    } else {
        mode(s)
            .ok_or_else(|| anyhow!("enter three or four octal digits or rwxr-xr-x permissions"))?
    };
    let mut bits = json!({});
    let mut sym = *b"---------";
    for (i, k) in keys {
        let on = n & bit(i) != 0;
        bits[k] = json!(on);
        if on {
            if i < 9 {
                sym[i] = b"rwx"[i % 3]
            } else {
                let j = i - 9;
                let p = j * 3 + 2;
                sym[p] = if sym[p] == b'x' { b"sst"[j] } else { b"SST"[j] }
            }
        }
    }
    let mut out = json!({"bits":bits,"octal":format!("{n:03o}"),"symbolic":std::str::from_utf8(&sym)?,"command":format!("chmod {n:03o} FILE")});
    let u = q.s("umask");
    if !u.is_empty() {
        let mask = mode(u)
            .filter(|m| u.len() <= 4 && *m <= 0o777)
            .ok_or_else(|| anyhow!("invalid umask"))?;
        out["effective"] = json!(format!("{:03o}", n & !mask))
    }
    Ok(out)
}
fn ua(s: &str) -> Result<Value> {
    ensure!(
        !s.is_empty() && s.len() <= 8192,
        "enter a User-Agent up to 8192 bytes"
    );
    let lower = s.to_lowercase();
    let has = |sub: &str| lower.contains(sub);
    let version = |sub: &str| {
        lower
            .split_once(sub)
            .map(|(_, v)| {
                v.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '_')
                    .next()
                    .unwrap_or_default()
                    .replace('_', ".")
            })
            .unwrap_or_default()
    };
    let mut device = if has("ipad") || has("tablet") || has("android") && !has("mobile") {
        "tablet"
    } else if has("mobile") || has("iphone") {
        "mobile"
    } else {
        "desktop"
    };
    let (mut browser, mut bv, mut engine) = ("Unknown", String::new(), "Unknown");
    if let Some(bot) =
        Regex::new(r"(?i)([\w-]*(?:bot|crawler|spider)[\w-]*)(?:/([\d.]+))?")?.captures(s)
    {
        browser = bot.get(1).expect("required bot name capture").as_str();
        bv = bot.get(2).map_or("", |m| m.as_str()).into();
        device = "bot";
    } else {
        for (prefix, name, e) in [
            ("curl/", "curl", "CLI"),
            ("wget/", "Wget", "CLI"),
            ("python-requests/", "Python Requests", "CLI"),
            ("go-http-client/", "Go HTTP Client", "CLI"),
            ("edgios/", "Edge", "WebKit"),
            ("edga/", "Edge", "Blink"),
            ("edg/", "Edge", "Blink"),
            ("edge/", "Edge", "EdgeHTML"),
            ("opr/", "Opera", "Blink"),
            ("samsungbrowser/", "Samsung Internet", "Blink"),
            ("crios/", "Chrome", "WebKit"),
            ("fxios/", "Firefox", "WebKit"),
            ("firefox/", "Firefox", "Gecko"),
            ("chrome/", "Chrome", "Blink"),
            ("version/", "Safari", "WebKit"),
            ("msie ", "Internet Explorer", "Trident"),
            ("rv:", "Internet Explorer", "Trident"),
        ] {
            if prefix == "rv:" && !has("trident/") || prefix == "version/" && !has("safari/") {
                continue;
            }
            bv = version(prefix);
            if !bv.is_empty() {
                browser = name;
                if e == "CLI" {
                    device = "cli"
                } else {
                    engine = e
                }
                break;
            }
        }
    }
    let (os, ov) = if has("windows nt ") {
        ("Windows", version("windows nt "))
    } else if has("android") {
        ("Android", version("android "))
    } else if has("iphone") || has("ipad") || has("ipod") {
        ("iOS", version("os "))
    } else if has("mac os x") {
        ("macOS", version("mac os x "))
    } else {
        (
            if has("cros") {
                "ChromeOS"
            } else if has("linux") {
                "Linux"
            } else {
                "Unknown"
            },
            String::new(),
        )
    };
    let arch = if has("arm64") || has("aarch64") {
        "arm64"
    } else if has("arm") {
        "arm"
    } else if ["x86_64", "amd64", "win64", "x64", "wow64"]
        .into_iter()
        .any(has)
    {
        "x86_64"
    } else if ["i686", "x86", "i386"].into_iter().any(has) {
        "x86"
    } else {
        "Unknown"
    };
    Ok(
        json!({"browser":browser,"browser_version":bv,"engine":engine,"os":os,"os_version":ov,"device_type":device,"arch":arch}),
    )
}
fn entities(s: &str) -> Result<Value> {
    let mut groups = BTreeMap::<&str, Vec<String>>::from([("ipv4", vec![]), ("ipv6", vec![])]);
    for (k, pat) in [
        (
            "emails",
            r#"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}"#,
        ),
        ("urls", r#"(?i)\b(?:https?://|ftp://|www\.)[^\s<>"']+"#),
        ("hashtags", r#"#[\pL\pN_]+"#),
        ("mentions", r#"@[\pL\pN_]+"#),
        ("phones", r#"\+?\(?[0-9][0-9() -]{5,26}[0-9]"#),
        ("ip", r"[0-9a-fA-F:.]+"),
    ] {
        let mut seen = HashSet::new();
        if k != "ip" {
            groups.insert(k, vec![]);
        }
        for m in Regex::new(pat)?.find_iter(s) {
            let mut v = m.as_str();
            match k{
"mentions"|"hashtags" if m.start()>0&&b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.+-".contains(&s.as_bytes()[m.start()-1])=>continue,
"urls"=>v=v.trim_end_matches(['.',',','!','?',':',';',')',']','}']),
"phones" if !(7..=15).contains(&v.bytes().filter(u8::is_ascii_digit).count())||v.len()==10&&v.as_bytes()[4]==b'-'&&v.as_bytes()[7]==b'-'=>continue,
"ip"=>{let v=v.trim_matches('.');if let Ok(a)=v.parse::<IpAddr>().or_else(|_|v.parse::<SocketAddr>().map(|s|s.ip())){let v=a.to_string();if seen.insert(v.clone()){groups.entry(if a.is_ipv4(){"ipv4"}else{"ipv6"}).or_default().push(v)}}continue}
_=>()
}
            if seen.insert(v.to_string()) {
                groups.entry(k).or_default().push(v.to_string())
            }
        }
    }
    let counts = groups
        .iter()
        .map(|(k, v)| (*k, v.len()))
        .collect::<BTreeMap<_, _>>();
    Ok(json!({"entities":groups,"counts":counts}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mode_roundtrip() -> Result<()> {
        for i in 0..=0o7777 {
            let s = format!("{i:03o}");
            let d = chmod(&Query(json!({})), &s)?;
            assert_eq!(
                mode(&format!(
                    "-{}",
                    d["symbolic"].as_str().expect("expected string")
                )),
                Some(i)
            );
            assert_eq!(chmod(&Query(json!({"bits":d["bits"]})), "")?["octal"], s);
        }
        for bad in ["7777x", "rwx------x", "778"] {
            assert!(mode(bad).is_none())
        }
        Ok(())
    }
    #[test]
    fn addresses() -> Result<()> {
        for s in [
            "B8:27:EB:12:34:56",
            "b8-27-eb-12-34-56",
            "b827.eb12.3456",
            "B827EB123456",
        ] {
            assert_eq!(
                mac(&Query(json!({})), s)?["link_local"],
                "fe80::ba27:ebff:fe12:3456"
            )
        }
        let m = mac(&Query(json!({"mode":"generate"})), "")?;
        assert_eq!(m["local"], true);
        assert_eq!(m["multicast"], false);
        for (s, want) in [
            ("fd00::1", "private"),
            ("::1", "loopback"),
            ("fe80::2", "link-local"),
            ("100.127.255.255", "CGNAT"),
            ("ff02::1", "multicast"),
            ("8.8.8.8", "public"),
        ] {
            assert_eq!(ip(s)?["scope"], want)
        }
        for (s, last, total) in [
            ("100.64.1.1/31", "100.64.1.1", "2"),
            ("127.0.0.1/32", "127.0.0.1", "1"),
            (
                "::/0",
                "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
                "340282366920938463463374607431768211456",
            ),
        ] {
            let v = cidr(&Query(json!({"other":last})), s)?;
            assert_eq!(v["last"], last);
            assert_eq!(v["contains"], true);
            assert_eq!(v["total"], total)
        }
        Ok(())
    }
    #[test]
    fn agents_and_entities() -> Result<()> {
        for (s, browser, device) in [
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/120.0 Edg/121.1",
                "Edge",
                "desktop",
            ),
            ("Googlebot/2.1", "Googlebot", "bot"),
            ("Android 13 Chrome/125.0", "Chrome", "tablet"),
        ] {
            let v = ua(s)?;
            assert_eq!(v["browser"], browser);
            assert_eq!(v["device_type"], device)
        }
        let e = entities(
            "a@example.com @test #abc #abc 192.0.2.1:80 2001:db8::1 https://a.example/).",
        )?;
        assert_eq!(e["entities"]["mentions"], json!(["@test"]));
        assert_eq!(e["counts"]["hashtags"], 1);
        assert_eq!(e["counts"]["ipv6"], 1);
        Ok(())
    }
}
