package links

import (
	"strings"
	"testing"
	"unicode/utf8"
)

func TestPlatforms(t *testing.T) {
	for input, want := range map[string]string{
		"av170001": "www.bilibili.com/video/BV17x411w7KC",
		"【视频】https://www.bilibili.com/video/BV17x411w7KC?spm_id_from=a。": "www.bilibili.com/video/BV17x411w7KC",
		"https://youtu.be/dQw4w9WgXcQ?si=a":                              "www.youtube.com/watch?v=dQw4w9WgXcQ",
		"https://youtube.com/shorts/dQw4w9WgXcQ":                         "www.youtube.com/watch?v=dQw4w9WgXcQ",
		"https://youtube.com/embed/dQw4w9WgXcQ":                          "www.youtube.com/watch?v=dQw4w9WgXcQ",
		"https://m.youtube.com/watch?v=dQw4w9WgXcQ":                      "www.youtube.com/watch?v=dQw4w9WgXcQ",
		"https://douyin.com/video/123":                                   "www.douyin.com/video/123",
		"https://tiktok.com/@u/video/123":                                "www.tiktok.com/@u/video/123",
		"https://twitter.com/u/status/123/photo/1":                       "x.com/u/status/123",
		"http://github.com/a/b.git":                                      "github.com/a/b",
		"https://redd.it/abc":                                            "www.reddit.com/comments/abc",
		"https://arxiv.org/pdf/2301.01234.pdf":                           "arxiv.org/abs/2301.01234",
		"https://dx.doi.org/10.1000/example":                             "doi.org/10.1000/example",
	} {
		r, e := Parse(input, "")
		if e != nil || r.Canonical != "https://"+want {
			t.Error(input, r, e)
		}
		if r.Platform == "YouTube" && !strings.Contains(r.Thumbnail, "dQw4w9WgXcQ") {
			t.Error(r)
		}
	}
}

func TestClean(t *testing.T) {
	for _, input := range []string{"复制 https://v.douyin.com/abc/ 打开抖音", "分享 https://xhslink.com/abc/，看看", "(https://b23.tv/abc/)"} {
		if !strings.HasSuffix(Extract(input), "/abc/") {
			t.Error(input)
		}
	}
	r, e := Parse("https://youtu.be/dQw4w9WgXcQ?si=1&x=%2f&utm_campaign=z&x=+#frag", "cleaned")
	if e != nil || len(r.Removed) != 2 || !strings.HasSuffix(r.Cleaned, "?x=%2f&x=+#frag") || !strings.HasPrefix(r.QR, "data:image/png;base64,iVBOR") {
		t.Error(e, r.Cleaned)
	}
	r, e = Parse("https://youtube.com.evil.org/?si=3&utm_x=a&X-Amz-Signature=x", "original")
	if e != nil || r.Platform != "Web" || r.Cleaned != r.Original || len(r.Warnings) != 1 || len(r.Removed) != 0 {
		t.Error(e)
	}
	if _, e = Parse("https://example.org/"+strings.Repeat("a", 300), "original"); e == nil {
		t.Error("QR overflow")
	}
}

func TestMetadata(t *testing.T) {
	var m Metadata
	m.extract(`<script><title>ignored</title></script><!--<title>skip</title>--><TITLE>A &amp; B</TITLE><meta content='A > B' property="og:title"><META name=og:site_name content=x><link href="/hello" rel='canonical'><meta property="og:image" content="https://example.org/img"><meta property=og:description content="` + strings.Repeat("汉", 2000) + `">`)
	if m.Title != "A & B" || m.OGTitle != "A > B" || m.Site != "x" || m.Image != "https://example.org/img" || m.Canonical != "/hello" || len(m.Description) != 4095 {
		t.Error(m)
	}
}

func FuzzBV(f *testing.F) {
	for _, n := range []int64{1, 170001, high - 1, high, 0, -1, 123456789012345} {
		f.Add(n)
	}
	f.Fuzz(func(t *testing.T, n int64) {
		s, e := AVToBV(n)
		if n <= 0 || n >= high {
			if e == nil {
				t.Fatal(n)
			}
			return
		}
		v, err := BVToAV(s)
		if e != nil || err != nil || v != n {
			t.Fatal(n, s)
		}
	})
}

func FuzzParse(f *testing.F) {
	f.Add("https://x.com/u/status/1?s=2")
	f.Add("BV17x411w7KC")
	f.Fuzz(func(t *testing.T, s string) {
		r, e := Parse(s, "")
		if e == nil && r.Original == "" {
			t.Fatal(s)
		}
	})
}

func FuzzStrip(f *testing.F) {
	f.Add("utm_source=x&x=%20")
	f.Add("sig=x&utm_a=y")
	f.Fuzz(func(t *testing.T, q string) {
		r, e := Parse("https://example.org/?"+q, "")
		if e == nil && len(r.Removed) == 0 && r.Original != r.Cleaned {
			t.Fatal(q)
		}
	})
}

func FuzzMetadata(f *testing.F) {
	f.Add("<title>x</title>")
	f.Fuzz(func(t *testing.T, s string) {
		var m Metadata
		m.extract(s)
		for _, v := range []string{m.Title, m.OGTitle, m.Description, m.Site, m.Image, m.Canonical} {
			if len(v) > 4096 || !utf8.ValidString(v) {
				t.Fatal(v)
			}
		}
	})
}
