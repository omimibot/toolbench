package tools

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"sort"
	"strings"
	"time"

	"github.com/omimibot/toolbench/internal/safehttp"
)

type HTTPRequest struct {
	Method, URL, Body string
	Headers           map[string]string
	AllowLoopback     bool `json:"allow_loopback"`
}

func HTTPClient(ctx context.Context, q HTTPRequest) (M, error) {
	start := time.Now()
	ctx, cancel := context.WithTimeout(ctx, 10*time.Second)
	defer cancel()
	switch q.Method {
	case "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD":
	default:
		return nil, errors.New("unsupported method")
	}
	req, err := http.NewRequestWithContext(ctx, q.Method, q.URL, strings.NewReader(q.Body))
	if err != nil {
		return nil, err
	}
	quote := func(s string) string { return "'" + strings.ReplaceAll(s, "'", "'\\''") + "'" }
	curl := []string{"curl -g --max-time 10 -X", q.Method}
	if q.Method == "HEAD" {
		curl = []string{"curl -g --max-time 10 -I"}
	}
	keys := make([]string, 0, len(q.Headers))
	for k := range q.Headers {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		v := q.Headers[k]
		switch strings.ToLower(k) {
		case "host", "connection", "transfer-encoding", "content-length", "upgrade", "trailer", "proxy-authorization", "proxy-connection", "x-toolbench-token":
			return nil, errors.New("reserved header: " + k)
		}
		req.Header.Set(k, v)
		curl = append(curl, "-H", quote(k+": "+v))
	}
	if q.Body != "" {
		curl = append(curl, "--data-raw", quote(q.Body))
	}
	curl = append(curl, "--", quote(q.URL))
	res, err := safehttp.New().RoundTrip(req, q.AllowLoopback)
	if err != nil {
		return nil, err
	}
	defer res.Body.Close()
	const limit = 2 << 20
	data, err := io.ReadAll(io.LimitReader(res.Body, limit+1))
	if err != nil {
		return nil, err
	}
	if len(data) > limit {
		return nil, errors.New("response exceeds 2 MiB")
	}
	var pretty bytes.Buffer
	if canIndent(data, limit) && json.Indent(&pretty, data, "", "  ") == nil && pretty.Len() <= limit {
		data = pretty.Bytes()
	}
	return M{"status": res.StatusCode, "duration_ms": time.Since(start).Milliseconds(), "headers": res.Header, "content_type": res.Header.Get("Content-Type"), "body": string(data), "curl": strings.Join(curl, " ")}, nil
}

// Estimate indentation before allocating. Deeply nested JSON can expand
// far beyond the response limit even when the wire representation is small.
func canIndent(data []byte, limit int) bool {
	if !json.Valid(data) {
		return false
	}
	size, depth := len(data), 0
	quoted := false
	for i := 0; i < len(data); i++ {
		b := data[i]
		if quoted && b == '\\' {
			i++
			continue
		}
		if b == '"' {
			quoted = !quoted
			continue
		}
		if quoted {
			continue
		}
		switch b {
		case '[', '{':
			depth++
			size += 1 + 2*depth
		case ']', '}':
			depth--
			size += 1 + 2*depth
		case ',':
			size += 1 + 2*depth
		case ':':
			size++
		}
		if size > limit {
			return false
		}
	}
	return true
}
