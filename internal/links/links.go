// Package links parses shared links offline and optionally inspects public pages.
package links

import (
	"encoding/base64"
	"errors"
	"net/url"
	"regexp"
	"slices"
	"strconv"
	"strings"

	"github.com/omimibot/toolbench/internal/qrcode"
	"github.com/omimibot/toolbench/internal/safehttp"
)

const alphabet = "FcwAPNKTMug3GV5Lj7EJnHpWsx4tb8haYeviqBz6rkCy12mUSDQX9RdoZf"
const high = 1 << 51
const xor = 23442827791579

var badID = errors.New("invalid Bilibili ID")

func swap(b []byte) { b[3], b[9] = b[9], b[3]; b[4], b[7] = b[7], b[4] }
func AVToBV(id int64) (string, error) {
	if id <= 0 || id >= high {
		return "", badID
	}
	b := []byte("BV1000000000")
	n := (id | high) ^ xor
	for i := 11; i >= 3; i-- {
		b[i] = alphabet[n%58]
		n /= 58
	}
	swap(b)
	return string(b), nil
}

func BVToAV(id string) (int64, error) {
	if len(id) != 12 || !strings.HasPrefix(id, "BV1") {
		return 0, badID
	}
	b := []byte(id)
	swap(b)
	var n int64
	for _, v := range b[3:] {
		i := strings.IndexByte(alphabet, v)
		if i < 0 {
			return 0, badID
		}
		n = n*58 + int64(i)
	}
	n = (n & (high - 1)) ^ xor
	if s, _ := AVToBV(n); s != id {
		return 0, badID
	}
	return n, nil
}

type Result struct {
	Original  string   `json:"original"`
	Cleaned   string   `json:"cleaned"`
	Removed   []string `json:"removed_params"`
	Warnings  []string `json:"warnings"`
	Platform  string   `json:"platform"`
	Canonical string   `json:"canonical,omitempty"`
	ID        string   `json:"video_id,omitempty"`
	BV        string   `json:"bv,omitempty"`
	AV        int64    `json:"av,omitempty"`
	Thumbnail string   `json:"thumbnail,omitempty"`
	QR        string   `json:"qr,omitempty"`
}

// A raw URL may contain punctuation that would terminate a prose snippet.
var share = regexp.MustCompile("(?i)https?://[^[:space:]<>\x22'【】《》。，、！？；：‘’“”\\p{Z}]+")
var bili = regexp.MustCompile(`^(BV1[A-Za-z0-9]{9}|[aA][vV][0-9]+)$`)

func Extract(s string) string {
	raw := share.FindString(s)
	if raw == "" && bili.MatchString(strings.TrimSpace(s)) {
		return "https://www.bilibili.com/video/" + strings.TrimSpace(s)
	}
	raw = strings.TrimRight(raw, ".,;！）")
	for _, pair := range []string{"()", "[]", "{}"} {
		extra := strings.Count(raw, pair[1:]) - strings.Count(raw, pair[:1])
		for ; extra > 0 && strings.HasSuffix(raw, pair[1:]); extra-- {
			raw = raw[:len(raw)-1]
		}
	}
	return raw
}

var hosts = map[string]string{
	"bilibili.com":         "Bilibili",
	"b23.tv":               "Bilibili",
	"youtube.com":          "YouTube",
	"youtu.be":             "YouTube",
	"youtube-nocookie.com": "YouTube",
	"douyin.com":           "Douyin",
	"tiktok.com":           "TikTok",
	"twitter.com":          "X",
	"x.com":                "X",
	"github.com":           "GitHub",
	"reddit.com":           "Reddit",
	"redd.it":              "Reddit",
	"arxiv.org":            "arXiv",
	"doi.org":              "DOI",
	"xiaohongshu.com":      "Xiaohongshu",
	"xhslink.com":          "Xiaohongshu",
}

func platform(h string) string {
	for domain, p := range hosts {
		if h == domain || strings.HasSuffix(h, "."+domain) {
			return p
		}
	}
	return "Web"
}

var tracking = map[string]string{
	"Bilibili":    "spm_id_from share_source share_medium share_plat share_session_id vd_source buvid",
	"YouTube":     "si feature",
	"X":           "s t",
	"TikTok":      "_r _t share_app_id",
	"Douyin":      "share_app_id share_iid share_link_id",
	"Reddit":      "share_id",
	"Xiaohongshu": "xsec_source app_platform app_version",
}

func clean(r *Result, u *url.URL) {
	if u.RawQuery == "" {
		return
	}
	keys := strings.Fields("fbclid gclid dclid msclkid mc_cid mc_eid " + tracking[r.Platform])
	var keep, removed []string
	for _, part := range strings.Split(u.RawQuery, "&") {
		name, _, _ := strings.Cut(part, "=")
		name, e := url.QueryUnescape(name)
		k := strings.ToLower(name)
		switch k {
		case "signature", "sig", "sign", "x-signature", "x-amz-credential", "x-goog-credential", "token", "expires", "policy", "key-pair-id", "x-amz-signature", "x-goog-signature", "w_rid", "xsec_token", "auth_key", "hmac", "sparams", "lsig":
			r.Warnings = append(r.Warnings, "Possibly signed URL. Query preserved.")
			return
		}
		if e == nil && (strings.HasPrefix(k, "utm_") || slices.Contains(keys, k)) {
			removed = append(removed, name)
		} else {
			keep = append(keep, part)
		}
	}
	if len(removed) > 0 {
		r.Removed = removed
		base, frag, has := strings.Cut(r.Original, "#")
		base, _, _ = strings.Cut(base, "?")
		if len(keep) > 0 {
			base += "?" + strings.Join(keep, "&")
		}
		if has {
			base += "#" + frag
		}
		r.Cleaned = base
	}
}

var youtubeID = regexp.MustCompile(`^[A-Za-z0-9_-]{11}$`)
var digits = regexp.MustCompile(`^[0-9]+$`)

func Parse(input, qr string) (Result, error) {
	raw := Extract(input)
	r := Result{Original: raw, Cleaned: raw, Removed: []string{}, Warnings: []string{}}
	u, e := safehttp.Parse(raw)
	if e != nil {
		return r, e
	}
	h := strings.ToLower(strings.TrimSuffix(u.Hostname(), "."))
	r.Platform = platform(h)
	clean(&r, u)
	path := strings.Trim(u.EscapedPath(), "/")
	p := strings.Split(path, "/")
	switch r.Platform {
	case "Bilibili":
		if len(p) >= 2 && p[0] == "video" {
			if !bili.MatchString(p[1]) {
				return r, badID
			}
			if strings.HasPrefix(p[1], "BV") {
				r.AV, e = BVToAV(p[1])
			} else {
				r.AV, e = strconv.ParseInt(p[1][2:], 10, 64)
			}
			if e != nil {
				return r, badID
			}
			r.BV, e = AVToBV(r.AV)
			if e != nil {
				return r, e
			}
			r.ID = r.BV
			r.Canonical = "https://www.bilibili.com/video/" + r.BV
		}
	case "YouTube":
		var id string
		switch {
		case h == "youtu.be":
			id = p[0]
		case p[0] == "watch":
			id = u.Query().Get("v")
		case len(p) > 1 && (p[0] == "shorts" || p[0] == "embed" || p[0] == "live"):
			id = p[1]
		}
		if youtubeID.MatchString(id) {
			r.ID = id
			r.Canonical = "https://www.youtube.com/watch?v=" + id
			r.Thumbnail = "https://i.ytimg.com/vi/" + id + "/hqdefault.jpg"
		}
	case "Douyin":
		id := u.Query().Get("modal_id")
		if len(p) > 1 && p[0] == "video" {
			id = p[1]
		}
		if digits.MatchString(id) {
			r.ID = id
			r.Canonical = "https://www.douyin.com/video/" + id
		}
	case "TikTok":
		if len(p) >= 3 && strings.HasPrefix(p[0], "@") && p[1] == "video" && digits.MatchString(p[2]) {
			r.ID = p[2]
			r.Canonical = "https://www.tiktok.com/" + p[0] + "/video/" + p[2]
		}
	case "X":
		if len(p) >= 3 && p[1] == "status" && digits.MatchString(p[2]) {
			r.ID = p[2]
			r.Canonical = "https://x.com/" + p[0] + "/status/" + p[2]
		}
	case "GitHub":
		if len(p) >= 2 && h == "github.com" {
			v, _ := url.Parse(r.Cleaned)
			v.Scheme = "https"
			v.Path = strings.TrimSuffix(v.Path, "/")
			if len(p) == 2 {
				v.Path = strings.TrimSuffix(v.Path, ".git")
			}
			r.Canonical = v.String()
		}
	case "Reddit":
		if h == "redd.it" {
			r.Canonical = "https://www.reddit.com/comments/" + p[0]
		} else if strings.Contains("/"+path, "/comments/") {
			r.Canonical = "https://www.reddit.com/" + path
		}
	case "arXiv":
		if len(p) > 1 && (p[0] == "abs" || p[0] == "pdf") {
			r.Canonical = "https://arxiv.org/abs/" + strings.TrimSuffix(strings.Join(p[1:], "/"), ".pdf")
		}
	case "DOI":
		if strings.HasPrefix(path, "10.") && len(p) > 1 {
			r.Canonical = "https://doi.org/" + path
		}
	}
	if qr != "" {
		target := r.Cleaned
		if qr == "original" {
			target = r.Original
		} else if qr != "cleaned" {
			return r, errors.New("choose original or cleaned")
		}
		code, e := qrcode.Encode([]byte(target))
		if e != nil {
			return r, errors.New("URL exceeds QR capacity")
		}
		png, e := code.PNG(6)
		if e != nil {
			return r, e
		}
		r.QR = "data:image/png;base64," + base64.StdEncoding.EncodeToString(png)
	}
	return r, nil
}
