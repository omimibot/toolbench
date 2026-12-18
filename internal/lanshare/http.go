package lanshare

import (
	"crypto/subtle"
	"embed"
	"encoding/json"
	"errors"
	"io"
	"mime"
	"net"
	"net/http"
	"net/url"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"time"
)

//go:embed client/*
var client embed.FS

func (s *session) handler() http.Handler {
	mux := http.NewServeMux()
	for route, file := range map[string]string{"/{$}": "index.html", "/client.js": "client.js", "/client.css": "client.css"} {
		data, _ := client.ReadFile("client/" + file)
		mux.HandleFunc("GET "+route, func(w http.ResponseWriter, r *http.Request) {
			w.Header().Set("Content-Type", mime.TypeByExtension(filepath.Ext(file)))
			w.Write(data)
		})
	}
	mux.HandleFunc("POST /pair", s.pair)
	mux.HandleFunc("GET /files", s.auth(s.list))
	mux.HandleFunc("GET /files/{id}", s.auth(s.download))
	mux.HandleFunc("POST /upload", s.auth(s.upload))
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		h := w.Header()
		h.Set("Cache-Control", "no-store")
		h.Set("Referrer-Policy", "no-referrer")
		h.Set("X-Content-Type-Options", "nosniff")
		h.Set("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")
		origin := "http://" + r.Host
		o := r.Header.Values("Origin")
		if !slices.Contains(s.state.URLs, origin) || len(o) > 1 || len(o) == 1 && o[0] != origin || r.Method == "POST" && len(o) != 1 {
			w.WriteHeader(403)
			return
		}
		if s.ctx.Err() != nil || !time.Now().Before(s.state.Expires) {
			w.WriteHeader(410)
			return
		}
		if path.Clean(r.URL.Path) != r.URL.Path || r.URL.RawPath != "" {
			http.NotFound(w, r)
			return
		}
		mux.ServeHTTP(w, r)
	})
}

func ipOf(r *http.Request) string { ip, _, _ := net.SplitHostPort(r.RemoteAddr); return ip }

func respond(w http.ResponseWriter, v any) {
	w.Header().Set("Content-Type", "application/json")
	json.NewEncoder(w).Encode(v)
}

func (s *session) pair(w http.ResponseWriter, r *http.Request) {
	http.NewResponseController(w).SetReadDeadline(time.Now().Add(5 * time.Second))
	var input struct {
		PIN string `json:"pin"`
	}
	b, err := io.ReadAll(http.MaxBytesReader(w, r.Body, 256))
	ip := ipOf(r)
	s.mu.Lock()
	defer s.mu.Unlock()
	now := time.Now()
	if s.ctx.Err() != nil || !now.Before(s.state.PINExpires) {
		w.WriteHeader(410)
		return
	}
	// The session-wide budget also caps the number of distinct IPs at 20.
	for k, a := range s.bad {
		for len(a) > 0 && now.Sub(a[0]) >= time.Minute {
			a = a[1:]
		}
		if len(a) == 0 {
			delete(s.bad, k)
		} else {
			s.bad[k] = a
		}
	}
	if s.state.Locked || len(s.bad[ip]) >= 5 || len(s.tokens) >= 512 {
		w.WriteHeader(429)
		return
	}
	if err != nil || json.Unmarshal(b, &input) != nil || subtle.ConstantTimeCompare([]byte(input.PIN), []byte(s.state.PIN)) != 1 {
		s.bad[ip] = append(s.bad[ip], now)
		s.failures++
		s.state.Locked = s.failures >= 20
		w.WriteHeader(401)
		return
	}
	token := random(32)
	s.tokens[s.key(token)] = true
	http.SetCookie(w, &http.Cookie{Name: "share_" + s.id, Value: token, Path: "/files/", SameSite: http.SameSiteStrictMode, HttpOnly: true, Expires: s.state.Expires})
	respond(w, map[string]string{"token": token})
}

func (s *session) auth(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		token := r.Header.Get("X-Share-Token")
		if token == "" && strings.HasPrefix(r.URL.Path, "/files/") {
			site := r.Header.Get("Sec-Fetch-Site")
			if c, e := r.Cookie("share_" + s.id); e == nil && (site == "" || site == "same-origin") {
				token = c.Value
			}
		}
		s.mu.Lock()
		ok := len(token) == 64 && s.tokens[s.key(token)]
		s.mu.Unlock()
		if !ok {
			w.WriteHeader(401)
			return
		}
		next(w, r)
	}
}

func (s *session) list(w http.ResponseWriter, r *http.Request) {
	s.mu.Lock()
	st := s.state
	s.mu.Unlock()
	respond(w, map[string]any{"files": st.Files, "allow_upload": st.Allow, "max_upload_mb": st.Limit})
}

func (s *session) record(t Transfer) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.state.Log = append(s.state.Log, t)
	if len(s.state.Log) > 200 {
		s.state.Log = s.state.Log[1:]
	}
}

type counter struct {
	http.ResponseWriter
	n      int64
	failed bool
}

func (c *counter) WriteHeader(code int) { c.failed = code >= 400; c.ResponseWriter.WriteHeader(code) }

func (c *counter) Write(b []byte) (int, error) {
	n, e := c.ResponseWriter.Write(b)
	c.n += int64(n)
	if e != nil {
		c.failed = true
	}
	return n, e
}

// Preserve net/http's optimized file transfer path when counting bytes.
func (c *counter) ReadFrom(src io.Reader) (int64, error) {
	n, err := io.Copy(c.ResponseWriter, src)
	c.n += n
	if err != nil {
		c.failed = true
	}
	return n, err
}

func (s *session) download(w http.ResponseWriter, r *http.Request) {
	select {
	case s.downloads <- struct{}{}:
		defer func() { <-s.downloads }()
	default:
		w.WriteHeader(429)
		return
	}
	s.mu.Lock()
	f, ok := s.items[r.PathValue("id")]
	s.mu.Unlock()
	if !ok {
		http.NotFound(w, r)
		return
	}
	name := f.Name
	if f.Folder {
		name += ".zip"
	}
	c := &counter{ResponseWriter: w}
	t := Transfer{time.Now(), "send", ipOf(r), name, 0, "failed"}
	defer func() { t.Bytes = c.n; s.record(t) }()
	w.Header().Set("Content-Disposition", mime.FormatMediaType("attachment", map[string]string{"filename": name}))
	if f.Folder {
		w.Header().Set("Content-Type", "application/zip")
		if r.Method != "HEAD" && f.archive(c) != nil {
			panic(http.ErrAbortHandler)
		}
	} else {
		src, e := f.entries[0].open()
		if e != nil {
			w.WriteHeader(410)
			return
		}
		defer src.Close()
		w.Header().Set("Content-Type", "application/octet-stream")
		http.ServeContent(c, r, name, f.entries[0].info.ModTime(), src)
	}
	if !c.failed && r.Context().Err() == nil {
		t.Status = "complete"
	}
}

func (s *session) upload(w http.ResponseWriter, r *http.Request) {
	if !s.state.Allow {
		w.WriteHeader(403)
		return
	}
	select {
	case s.uploads <- struct{}{}:
		defer func() { <-s.uploads }()
	default:
		w.WriteHeader(429)
		return
	}
	name, e := url.QueryUnescape(r.Header.Get("X-File-Name"))
	if e != nil || !safeName(name) {
		w.WriteHeader(400)
		return
	}
	t := Transfer{time.Now(), "receive", ipOf(r), name, 0, "failed"}
	defer func() { s.record(t) }()
	p, n, e := save(s.state.Inbox, http.MaxBytesReader(w, r.Body, s.state.Limit<<20))
	t.Bytes = n
	if e != nil {
		var large *http.MaxBytesError
		if errors.As(e, &large) {
			w.WriteHeader(413)
		} else {
			w.WriteHeader(400)
		}
		return
	}
	s.mu.Lock()
	if r.Context().Err() != nil || s.ctx.Err() != nil {
		s.mu.Unlock()
		os.Remove(p)
		return
	}
	f := File{filepath.Base(p), name, n, false}
	s.state.Received = append(s.state.Received, f)
	s.mu.Unlock()
	t.Status = "complete"
	w.WriteHeader(201)
}
