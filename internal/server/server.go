package server

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/omimibot/toolbench/internal/lanshare"
	"github.com/omimibot/toolbench/internal/media"
	"github.com/omimibot/toolbench/internal/memory"
	"github.com/omimibot/toolbench/internal/tools"
	"github.com/omimibot/toolbench/internal/vault"
)

// New creates a fresh session for the exact host:port returned by the listener.
func New(host string) http.Handler {
	return NewWithMemory(host, memory.NewManager(memory.WithConfigPath(""), memory.WithSettleDelay(0)))
}

// NewWithMemory creates a fresh session bound to a specific memory manager.
func NewWithMemory(host string, mgr *memory.Manager) http.Handler {
	v, _ := vault.New("")
	return NewWithServices(host, mgr, v)
}

func NewWithServices(host string, mgr *memory.Manager, v *vault.Manager) http.Handler {
	return withMedia(host, mgr, v, mediaManager())
}
func withMedia(host string, mgr *memory.Manager, v *vault.Manager, jobs *media.Manager) http.Handler {
	return withShare(host, mgr, v, jobs, lanshare.New(context.Background()))
}
func withShare(host string, mgr *memory.Manager, v *vault.Manager, jobs *media.Manager, share *lanshare.Manager) http.Handler {
	if mgr == nil {
		mgr = memory.NewManager(memory.WithConfigPath(""), memory.WithSettleDelay(0))
	}
	var key [32]byte
	if _, e := rand.Read(key[:]); e != nil {
		panic(e)
	}
	token := hex.EncodeToString(key[:])
	mux := http.NewServeMux()
	registerAssets(mux, token)
	registerVault(mux, v)
	registerLinks(mux, jobs)
	registerStudio(mux)
	registerPower(mux)
	registerShare(mux, share)
	for path, f := range map[string]func() tools.M{"system": tools.System, "ports": tools.Ports} {
		mux.HandleFunc("GET /api/"+path, func(w http.ResponseWriter, r *http.Request) { reply(w, 200, f()) })
	}
	mux.HandleFunc("GET /api/memory/status", func(w http.ResponseWriter, r *http.Request) {
		reply(w, 200, mgr.Status())
	})
	mux.HandleFunc("POST /api/memory/policy", func(w http.ResponseWriter, r *http.Request) {
		p := mgr.Policy()
		if !decodeStrict(w, r, 1<<20, &p) {
			return
		}
		if _, err := mgr.UpdatePolicy(p); err != nil {
			fail(w, 400, err.Error())
			return
		}
		reply(w, 200, mgr.Status())
	})
	slots := make(chan struct{}, 4)
	mux.HandleFunc("POST /api/memory/clean", func(w http.ResponseWriter, r *http.Request) {
		select {
		case slots <- struct{}{}:
			defer func() { <-slots }()
		default:
			fail(w, 429, "busy")
			return
		}
		var req memory.CleanRequest
		if !decodeStrict(w, r, 1<<20, &req) {
			return
		}
		if err := memory.ValidateCleanRequest(req); err != nil {
			fail(w, 400, err.Error())
			return
		}
		res := mgr.Clean(r.Context(), "manual", req)
		reply(w, 200, tools.M{"result": res, "status": mgr.Status()})
	})
	for path, f := range map[string]tools.Handler{
		"probe":            nil,
		"ctf/chain":        tools.Chain,
		"ctf/decode":       tools.Decode,
		"ctf/inspect":      tools.Inspect,
		"disk/analyze":     tools.Disk,
		"disk/duplicates":  tools.Duplicates,
		"logs/analyze":     tools.Logs,
		"logs/ctf":         tools.Forensics,
		"security/regex":   tools.Regex,
		"security/archive": tools.Archive,
		"security/ignore":  tools.Ignore,
		"dev/cron":         tools.Cron, "dev/cidr": tools.CIDR, "dev/color": tools.Color, "dev/secrets": tools.Secrets,
		"dev/json":             tools.JSON,
		"system/dns":           nil,
		"security/tls-inspect": nil,
		"dev/ascii":            tools.ASCII,
		"convert/svg":          tools.SVG,
		"dev/jwt":              tools.JWT,
		"dev/hash":             tools.Hash,
		"dev/time":             tools.Time,
		"dev/diff":             tools.Diff,
	} {
		mux.HandleFunc("POST /api/"+path, func(w http.ResponseWriter, r *http.Request) {
			select {
			case slots <- struct{}{}:
				defer func() { <-slots }()
			default:
				fail(w, 429, "busy")
				return
			}
			var q *tools.Request
			dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, 6<<20))
			dec.DisallowUnknownFields()
			if dec.Decode(&q) != nil || q == nil || dec.Decode(new(any)) != io.EOF {
				fail(w, 400, "invalid or oversized JSON request")
				return
			}
			var m tools.M
			var e error
			switch path {
			case "system/dns":
				m, e = tools.DNS(r.Context(), *q)
			case "security/tls-inspect":
				m, e = tools.TLSInspect(r.Context(), *q)
			case "probe":
				m, e = tools.ProbeContext(r.Context(), *q)
			default:
				m, e = f(*q)
			}
			if e != nil {
				fail(w, 400, e.Error())
				return
			}
			reply(w, 200, m)
		})
	}
	return middleware(host, token, mux)
}

func decodeStrict(w http.ResponseWriter, r *http.Request, maxBytes int64, dst any) bool {
	body, err := io.ReadAll(io.LimitReader(http.MaxBytesReader(w, r.Body, maxBytes), maxBytes+1))
	if err != nil || int64(len(body)) > maxBytes {
		fail(w, 400, "invalid or oversized JSON request")
		return false
	}
	trimmed := strings.TrimSpace(string(body))
	if trimmed == "" || trimmed == "null" {
		fail(w, 400, "invalid or oversized JSON request")
		return false
	}
	dec := json.NewDecoder(strings.NewReader(trimmed))
	dec.DisallowUnknownFields()
	if dec.Decode(dst) != nil || dec.Decode(new(any)) != io.EOF {
		fail(w, 400, "invalid or oversized JSON request")
		return false
	}
	return true
}

func reply(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	json.NewEncoder(w).Encode(v)
}

func fail(w http.ResponseWriter, status int, msg string) { reply(w, status, tools.M{"error": msg}) }

func Serve(ctx context.Context, addr string, ready func(string)) error {
	return ServeWithMemory(ctx, addr, memory.NewManager(), ready)
}

func ServeWithMemory(ctx context.Context, addr string, mgr *memory.Manager, ready func(string)) error {
	dir, err := os.UserConfigDir()
	if err != nil {
		return err
	}
	v, err := vault.New(filepath.Join(dir, "toolbench", "vault", "vault.json"))
	if err != nil {
		return err
	}
	return ServeWithServices(ctx, addr, mgr, v, ready)
}

func ServeWithServices(ctx context.Context, addr string, mgr *memory.Manager, v *vault.Manager, ready func(string)) error {
	defer v.Close()
	h, _, e := net.SplitHostPort(addr)
	if e != nil || h != "127.0.0.1" {
		return fmt.Errorf("use 127.0.0.1:port")
	}
	l, e := net.Listen("tcp4", addr)
	if e != nil {
		return e
	}
	if mgr == nil {
		mgr = memory.NewManager()
	}
	mgr.Start(ctx)
	host := l.Addr().String()
	jobs := mediaManager()
	defer jobs.Close()
	share := lanshare.New(ctx)
	defer share.Close()
	s := http.Server{Handler: withShare(host, mgr, v, jobs, share), ReadHeaderTimeout: 5 * time.Second, ReadTimeout: 30 * time.Second, IdleTimeout: 60 * time.Second}
	done := make(chan error, 1)
	go func() { done <- s.Serve(l) }()
	ready("http://" + host)
	select {
	case e := <-done:
		if errors.Is(e, http.ErrServerClosed) {
			return nil
		}
		return e
	case <-ctx.Done():
		c, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		return s.Shutdown(c)
	}
}
