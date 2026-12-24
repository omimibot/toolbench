use serde_json::json;
use toolbench::{links::parse, safehttp};

#[test]
fn signed_links_are_opaque() {
    for k in [
        "X-Amz-Algorithm",
        "%58-AmZ-Signature",
        "X-Goog-Date",
        "Signature",
        "EXPIRES",
        "Policy",
        "Key-Pair-Id",
        "token",
        "sig",
        "auth_key",
        "sign",
        "wsSecret",
        "wsTime",
        "w_rid",
        "xsec_token",
        "access_token",
    ] {
        let url = format!(
            "https://youtu.be/dQw4w9WgXcQ?utm_m=1&t=10&{k}=a%2fb+%20==&si=x&si=y#utm_campaign=z"
        );
        let r = parse(&url, "").unwrap();
        assert_eq!(r["cleaned"], url);
        assert_eq!(r["canonical"], url);
        assert_eq!(r["removed_params"], json!([]));
        assert_eq!(r["warnings"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn clean_preserves_raw_parameters_and_routes() {
    for (before, after) in [
        (
            "?%55Tm%5FSource=1&A=%2f&utM_source=2&A=+&%66bclid=3#chapter",
            "?A=%2f&A=+#chapter",
        ),
        ("?utm_source=1#utm_medium=2", ""),
        ("#section?utm_source=x&t=30", "#section?t=30"),
        ("#/song?id=123&utm_term=x", "#/song?id=123"),
        ("#t=5&UTM_source=1", "#t=5"),
        ("?t=one&t=two#utm_notes", "?t=one&t=two#utm_notes"),
        ("?utm_x=a#access_token=x", "?utm_x=a#access_token=x"),
        ("?x=a%26utm_x%3Dz&x=%25&utm_x=a", "?x=a%26utm_x%3Dz&x=%25"),
    ] {
        let r = parse(&format!("https://example.org/{before}"), "").unwrap();
        assert_eq!(r["cleaned"], format!("https://example.org/{after}"));
    }
    let r = parse(
        "【测试】https://www.bilibili.com/video/av170001?P=2&vd_source=a&t=15&p=3。",
        "",
    )
    .unwrap();
    assert_eq!(
        r["canonical"],
        "https://www.bilibili.com/video/BV17x411w7KC?P=2&t=15&p=3"
    );
    assert_eq!(r["title"], "测试");
    for path in [
        "youtube.com/watch?v=dQw4w9WgXcQ&",
        "youtube.com/live/dQw4w9WgXcQ?",
        "youtu.be/dQw4w9WgXcQ?",
        "youtube-nocookie.com/embed/dQw4w9WgXcQ?",
        "m.youtube.com/shorts/dQw4w9WgXcQ?",
    ] {
        let r = parse(
            &format!("https://{path}t=2&list=a%2Fb&index=3&%73i=x&SI=y"),
            "",
        )
        .unwrap();
        assert_eq!(
            r["canonical"],
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=2&list=a%2Fb&index=3"
        );
        assert_eq!(r["removed_params"], json!(["si", "SI"]));
    }
}
#[test]
fn canonical_content() {
    for (input, platform, id, canonical) in [
        (
            "ep345",
            "Bilibili",
            "ep345",
            "www.bilibili.com/bangumi/play/ep345",
        ),
        (
            "https://m.bilibili.com/bangumi/play/ss42",
            "Bilibili",
            "ss42",
            "www.bilibili.com/bangumi/play/ss42",
        ),
        (
            "https://douyin.com/note/123",
            "Douyin",
            "123",
            "www.douyin.com/note/123",
        ),
        (
            "https://douyin.com/?modal_id=123",
            "Douyin",
            "123",
            "www.douyin.com/video/123",
        ),
        (
            "https://xiaohongshu.com/discovery/item/ab12",
            "Xiaohongshu",
            "ab12",
            "www.xiaohongshu.com/explore/ab12",
        ),
        (
            "https://xiaohongshu.com/explore/abc",
            "Xiaohongshu",
            "abc",
            "www.xiaohongshu.com/explore/abc",
        ),
        (
            "https://tiktok.com/@abc/video/123?_t=x",
            "TikTok",
            "123",
            "www.tiktok.com/@abc/video/123",
        ),
        (
            "https://twitter.com/a/status/22?s=1&t=2",
            "X",
            "22",
            "x.com/a/status/22?t=2",
        ),
        (
            "http://github.com/a/b.git",
            "GitHub",
            "a/b",
            "github.com/a/b",
        ),
        (
            "https://redd.it/ab23",
            "Reddit",
            "ab23",
            "www.reddit.com/comments/ab23",
        ),
        (
            "https://open.spotify.com/track/a12?si=1",
            "Spotify",
            "a12",
            "open.spotify.com/track/a12",
        ),
        (
            "https://music.163.com/#/song?id=123&utm_source=x",
            "NetEase Cloud Music",
            "123",
            "music.163.com/song?id=123",
        ),
    ] {
        let r = parse(input, "").unwrap();
        assert_eq!(r["platform"], platform);
        assert_eq!(r["content_id"], id);
        assert_eq!(r["canonical"], format!("https://{canonical}"));
    }
    for (host, platform) in [
        ("b23.tv", "Bilibili"),
        ("v.douyin.com", "Douyin"),
        ("xhslink.com/a", "Xiaohongshu"),
    ] {
        let r = parse(&format!("https://{host}/AbC/?utm_source=a"), "").unwrap();
        assert_eq!(r["short_code"], "AbC");
        assert_eq!(r["platform"], platform);
        assert_eq!(r["canonical"], r["cleaned"]);
        assert!(r["hint"].is_string());
    }
}
#[test]
fn non_public_addresses() {
    for address in [
        "[::ffff:7f00:1]",
        "[::ffff:192.168.0.1]",
        "[fd00::1]",
        "[fe80::1]",
        "100.127.255.255",
        "169.254.1.1",
        "127.0.0.1",
    ] {
        assert!(safehttp::parse(&format!("https://{address}/")).is_err());
    }
}
#[cfg(unix)]
#[tokio::test]
async fn rejects_ancestor_links_before_tool_detection() {
    let d = tempfile::tempdir().unwrap();
    let alias = d.path().join("alias");
    std::os::unix::fs::symlink(d.path(), &alias).unwrap();
    std::fs::write(d.path().join("video.mp4"), "input").unwrap();
    let m = toolbench::media::Manager::new(d.path().into());
    let q = serde_json::from_value(json!({"input":alias.join("video.mp4"),"preset":"audio-wav"}))
        .unwrap();
    assert_eq!(m.transcode(q).await, Err("unsafe media directory"));
    m.close().await;
}
