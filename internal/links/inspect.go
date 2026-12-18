package links

import (
	"bytes"
	"context"
	"html"
	"io"
	"regexp"
	"strings"
	"unicode/utf8"

	"github.com/omimibot/toolbench/internal/safehttp"
)

type Metadata struct {
	safehttp.Response
	Title       string `json:"title"`
	OGTitle     string `json:"og:title"`
	Description string `json:"og:description"`
	Site        string `json:"og:site_name"`
	Image       string `json:"og:image"`
	Canonical   string `json:"canonical"`
}

var tags = regexp.MustCompile(`(?is)<!--.*?-->|<script\b.*?</script\s*>|<title\b[^>]*>(.*?)</title\s*>|<(meta|link)\b((?:[^>"']|"[^"]*"|'[^']*')*)>`)
var attr = regexp.MustCompile(`(?i)([a-z_:][-a-z0-9_:.]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))`)

func field(s string) string {
	return truncate(strings.TrimSpace(html.UnescapeString(s)))
}
func truncate(s string) string {
	s = strings.ToValidUTF8(s, "�")
	if len(s) > 4096 {
		s = s[:4096]
		for !utf8.ValidString(s) {
			s = s[:len(s)-1]
		}
	}
	return s
}

func (m *Metadata) extract(s string) {
	for _, t := range tags.FindAllStringSubmatch(s, -1) {
		if t[1] != "" && m.Title == "" {
			m.Title = field(t[1])
		}
		if t[2] == "" {
			continue
		}
		a := map[string]string{}
		for _, v := range attr.FindAllStringSubmatch(t[3], -1) {
			a[strings.ToLower(v[1])] = v[2] + v[3] + v[4]
		}
		if strings.EqualFold(t[2], "link") {
			if strings.EqualFold(a["rel"], "canonical") && m.Canonical == "" {
				m.Canonical = field(a["href"])
			}
			continue
		}
		key := a["property"]
		if key == "" {
			key = a["name"]
		}
		dest := map[string]*string{"og:title": &m.OGTitle, "og:description": &m.Description, "og:site_name": &m.Site, "og:image": &m.Image}[strings.ToLower(key)]
		if dest != nil && *dest == "" {
			*dest = field(a["content"])
		}
	}
}

func Inspect(ctx context.Context, raw string) (Metadata, error) {
	var m Metadata
	var b bytes.Buffer
	res, e := safehttp.New().Fetch(ctx, raw, 1<<20, func(safehttp.Response) (io.Writer, error) { return &b, nil })
	m.Response = res
	m.ContentType = truncate(res.ContentType)
	m.FinalURL = truncate(res.FinalURL)
	for i, s := range m.Redirects {
		m.Redirects[i] = truncate(s)
	}
	if e == nil {
		m.extract(b.String())
	}
	return m, e
}
