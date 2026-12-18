package server

import (
	"context"
	"fmt"
	"net/http"
	"os"
	"path/filepath"

	"github.com/omimibot/toolbench/internal/links"
	"github.com/omimibot/toolbench/internal/media"
)

func mediaManager() *media.Manager {
	home, e := os.UserHomeDir()
	if e != nil {
		return media.New("")
	}
	return media.New(filepath.Join(home, "Downloads", "Toolbench"))
}

func postLink[T any](mux *http.ServeMux, path string, fn func(context.Context, T) (any, error)) {
	mux.HandleFunc("POST /api/links/"+path, func(w http.ResponseWriter, r *http.Request) {
		var req T
		if !decodeStrict(w, r, 64<<10, &req) {
			return
		}
		v, e := fn(r.Context(), req)
		if e != nil {
			fail(w, 400, e.Error())
			return
		}
		reply(w, 200, v)
	})
}

func registerLinks(mux *http.ServeMux, m *media.Manager) {
	type target struct {
		URL string `json:"url"`
	}
	postLink(mux, "parse", func(_ context.Context, q struct {
		Input string `json:"input"`
		QR    string `json:"qr"`
	}) (any, error) {
		return links.Parse(q.Input, q.QR)
	})
	slots := make(chan struct{}, 4)
	bounded := func(fn func(context.Context, string) (any, error)) func(context.Context, target) (any, error) {
		return func(ctx context.Context, q target) (any, error) {
			select {
			case slots <- struct{}{}:
				defer func() { <-slots }()
			default:
				return nil, fmt.Errorf("busy")
			}
			return fn(ctx, q.URL)
		}
	}
	postLink(mux, "inspect", bounded(func(ctx context.Context, s string) (any, error) { return links.Inspect(ctx, s) }))
	mux.HandleFunc("GET /api/links/media/status", func(w http.ResponseWriter, r *http.Request) { reply(w, 200, m.Status()) })
	postLink(mux, "media/probe", bounded(func(ctx context.Context, s string) (any, error) { return media.Probe(ctx, s) }))
	postLink(mux, "media/transcode", func(_ context.Context, q media.TranscodeRequest) (any, error) { return m.Transcode(q) })
	postLink(mux, "media/download", func(ctx context.Context, q media.Request) (any, error) { return m.Start(ctx, q) })
	postLink(mux, "media/cancel", func(_ context.Context, q struct {
		ID string `json:"id"`
	}) (any, error) {
		return struct{}{}, m.Cancel(q.ID)
	})
}
