// Package media runs fixed, public media workflows using trusted local companions.
package media

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"time"

	"github.com/omimibot/toolbench/internal/safehttp"
)

type Tool struct {
	Path      string `json:"path"`
	Version   string `json:"version"`
	Available bool   `json:"available"`
}

func find(name string) string {
	p, e := exec.LookPath(name)
	if e != nil || !filepath.IsAbs(p) || runtime.GOOS == "windows" && !strings.EqualFold(filepath.Ext(p), ".exe") {
		return ""
	}
	return p
}

func command(ctx context.Context, path string, args ...string) *exec.Cmd {
	cmd := exec.CommandContext(ctx, path, args...)
	for _, v := range os.Environ() {
		k, _, _ := strings.Cut(v, "=")
		if !strings.HasSuffix(strings.ToUpper(k), "PROXY") {
			cmd.Env = append(cmd.Env, v)
		}
	}
	cmd.WaitDelay = time.Second
	tree(cmd)
	return cmd
}

type bounded struct {
	buf bytes.Buffer
	max int
}

func (b *bounded) Write(p []byte) (int, error) {
	if b.buf.Len()+len(p) > b.max {
		return 0, errors.New("companion output too large")
	}
	return b.buf.Write(p)
}

func capture(ctx context.Context, path string, max int, args ...string) ([]byte, error) {
	b := bounded{max: max}
	cmd := command(ctx, path, args...)
	cmd.Stdout = &b
	if e := cmd.Run(); e != nil {
		return nil, errors.New("companion failed or output exceeded limit")
	}
	return b.buf.Bytes(), nil
}

func discover(ctx context.Context, name string) Tool {
	t := Tool{Path: find(name)}
	if t.Path == "" {
		return t
	}
	ctx, cancel := context.WithTimeout(ctx, 3*time.Second)
	defer cancel()
	args := []string{"--ignore-config", "--no-plugin-dirs", "--version"}
	if name == "ffmpeg" {
		args = []string{"-version"}
	}
	b, e := capture(ctx, t.Path, 64<<10, args...)
	if e == nil {
		t.Version, _, _ = strings.Cut(strings.TrimSpace(string(b)), "\n")
		t.Available = t.Version != ""
	}
	return t
}

type Format struct {
	ID     string `json:"format_id"`
	Ext    string `json:"ext"`
	Video  string `json:"vcodec"`
	Audio  string `json:"acodec"`
	Height int    `json:"height"`
	Note   string `json:"format_note"`
	DRM    bool   `json:"has_drm"`
}

type Info struct {
	Title     string   `json:"title"`
	Uploader  string   `json:"uploader"`
	Duration  float64  `json:"duration"`
	Platform  string   `json:"extractor"`
	Thumbnail string   `json:"thumbnail"`
	Formats   []Format `json:"formats"`
	Subtitles map[string][]struct {
		Ext string `json:"ext"`
	} `json:"subtitles"`
	DRM          bool   `json:"has_drm"`
	Availability string `json:"availability"`
}

var unavailable = errors.New("yt-dlp unavailable")

func Probe(ctx context.Context, raw string) (Info, error) {
	ctx, cancel := context.WithTimeout(ctx, 30*time.Second)
	defer cancel()
	if e := safehttp.New().Validate(ctx, raw); e != nil {
		return Info{}, e
	}
	return probe(ctx, find("yt-dlp"), raw)
}

func probe(ctx context.Context, path, raw string) (Info, error) {
	var i Info
	if path == "" {
		return i, unavailable
	}
	b, e := capture(ctx, path, 4<<20, "--ignore-config", "--no-plugin-dirs", "--no-playlist", "--skip-download", "--dump-single-json", "--no-warnings", "--", raw)
	if e != nil {
		return i, e
	}
	if json.Unmarshal(b, &i) != nil || i.DRM || i.Availability != "" && i.Availability != "public" && i.Availability != "unlisted" {
		return Info{}, errors.New("invalid or restricted media")
	}
	formats := i.Formats[:0]
	for _, f := range i.Formats {
		if !f.DRM {
			formats = append(formats, f)
		}
	}
	if len(i.Formats) > 0 && len(formats) == 0 {
		return Info{}, errors.New("DRM media is unsupported")
	}
	i.Formats = formats
	return i, nil
}
