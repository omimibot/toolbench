package media

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"mime"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/omimibot/toolbench/internal/safehttp"
)

type Request struct {
	URL       string `json:"url"`
	Preset    string `json:"preset"`
	Subtitles bool   `json:"subtitles"`
}

type Job struct {
	ID       string   `json:"id"`
	Preset   string   `json:"preset"`
	State    string   `json:"state"`
	Progress int      `json:"progress"`
	Files    []string `json:"files,omitempty"`
	Error    string   `json:"error,omitempty"`
}

type work struct {
	Job
	req    Request
	local  *TranscodeRequest
	ctx    context.Context
	cancel context.CancelFunc
}

type Manager struct {
	mu     sync.Mutex
	dir    string
	jobs   []*work
	active int
	once   sync.Once
	yt, ff Tool
	fetch  func(context.Context, string, int64, func(safehttp.Response) (io.Writer, error)) (safehttp.Response, error)
	wg     sync.WaitGroup
	closed bool
}

func New(dir string) *Manager { return &Manager{dir: dir, fetch: safehttp.New().Fetch} }
func (m *Manager) discover() {
	m.once.Do(func() {
		m.yt = discover(context.Background(), "yt-dlp")
		m.ff = discover(context.Background(), "ffmpeg")
	})
}

func (m *Manager) Status() map[string]any {
	m.discover()
	m.mu.Lock()
	defer m.mu.Unlock()
	jobs := []Job{}
	for i := len(m.jobs) - 1; i >= 0; i-- {
		jobs = append(jobs, m.jobs[i].Job)
	}
	return map[string]any{"yt_dlp": m.yt, "ffmpeg": m.ff, "directory": m.dir, "jobs": jobs}
}

var presets = map[string]string{
	"best":      "bv*+ba/b",
	"1080p":     "bv*[height<=1080]+ba/b[height<=1080]",
	"720p":      "bv*[height<=720]+ba/b[height<=720]",
	"audio-mp3": "ba/b",
	"audio-m4a": "ba/b",
	"direct":    "",
}

func (m *Manager) Start(ctx context.Context, r Request) (Job, error) {
	if _, ok := presets[r.Preset]; !ok || r.Preset == "direct" && r.Subtitles {
		return Job{}, errors.New("invalid preset or subtitles")
	}
	if e := safehttp.New().Validate(ctx, r.URL); e != nil {
		return Job{}, e
	}
	if r.Preset != "direct" {
		m.discover()
		if !m.yt.Available {
			return Job{}, unavailable
		}
		if !m.ff.Available && r.Preset != "best" {
			return Job{}, errors.New("preset requires ffmpeg")
		}
	}
	return m.enqueue(r, nil)
}

func (m *Manager) enqueue(r Request, local *TranscodeRequest) (Job, error) {
	var id [16]byte
	if _, e := rand.Read(id[:]); e != nil {
		return Job{}, e
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	queued := 0
	for _, w := range m.jobs {
		if w.State == "queued" {
			queued++
		}
	}
	if queued >= 10 || m.closed {
		return Job{}, errors.New("queue unavailable")
	}
	if len(m.jobs) >= 32 {
		for i, w := range m.jobs {
			if w.State != "running" && w.State != "queued" {
				m.jobs = append(m.jobs[:i], m.jobs[i+1:]...)
				break
			}
		}
	}
	w := &work{Job: Job{ID: hex.EncodeToString(id[:]), State: "queued", Preset: r.Preset}, req: r, local: local}
	w.ctx, w.cancel = context.WithCancel(context.Background())
	m.jobs = append(m.jobs, w)
	m.schedule()
	return w.Job, nil
}

func (m *Manager) schedule() {
	for _, w := range m.jobs {
		if m.active >= 2 || m.closed {
			return
		}
		if w.State != "queued" {
			continue
		}
		m.active++
		w.State = "running"
		m.wg.Add(1)
		go func() {
			defer m.wg.Done()
			files, e := m.run(w)
			m.mu.Lock()
			defer m.mu.Unlock()
			m.active--
			switch {
			case e == nil:
				w.State = "done"
				w.Files = files
				w.Progress = 100
			case w.ctx.Err() != nil:
				w.State = "canceled"
			default:
				w.State = "failed"
				w.Error = e.Error()
			}
			w.req.URL = ""
			w.local = nil
			w.cancel()
			m.schedule()
		}()
	}
}

func (m *Manager) Cancel(id string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	for _, w := range m.jobs {
		if w.ID == id && (w.State == "running" || w.State == "queued") {
			w.cancel()
			if w.State == "queued" {
				w.State = "canceled"
				w.req.URL = ""
				w.local = nil
			}
			return nil
		}
	}
	return errors.New("no active job with this ID")
}

func (m *Manager) Close() {
	m.mu.Lock()
	m.closed = true
	for _, w := range m.jobs {
		if w.State == "queued" {
			w.State = "canceled"
			w.req.URL = ""
			w.local = nil
		}
		w.cancel()
	}
	m.mu.Unlock()
	m.wg.Wait()
}

var output = regexp.MustCompile(`^media\.(gif|mp4|mkv|webm|mov|m4a|aac|mp3|flac|ogg|opus|wav|m4v|(?:[a-zA-Z0-9_-]{1,32}\.)?(?:vtt|srt|ass|lrc|ttml))$`)

func (m *Manager) run(w *work) ([]string, error) {
	stage := filepath.Join(m.dir, ".staging")
	if !filepath.IsAbs(m.dir) {
		return nil, errors.New("download directory unavailable")
	}
	for _, d := range []string{m.dir, stage} {
		if e := os.MkdirAll(d, 0700); e != nil {
			return nil, e
		}
		if st, e := os.Lstat(d); e != nil || !st.IsDir() {
			return nil, errors.New("unsafe download directory")
		}
	}
	dir := filepath.Join(stage, w.ID)
	if e := os.Mkdir(dir, 0700); e != nil {
		return nil, e
	}
	defer os.RemoveAll(dir)
	ctx, cancel := context.WithTimeout(w.ctx, time.Hour)
	defer cancel()
	progress := func(n int) { m.mu.Lock(); w.Progress = n; m.mu.Unlock() }
	var e error
	if w.local != nil {
		e = m.transcode(ctx, dir, *w.local)
	} else if w.Preset == "direct" {
		e = m.direct(ctx, dir, w.req.URL)
	} else {
		e = m.download(ctx, w.req, dir, progress)
	}
	if e != nil {
		return nil, e
	}
	return publish(ctx, dir, m.dir, w.ID)
}

// Hard linking creates each destination atomically and fails if it exists.
// The staging directory is always removed by the caller.
func publish(ctx context.Context, dir, dest, id string) ([]string, error) {
	if st, e := os.Lstat(dir); e != nil || !st.IsDir() {
		return nil, errors.New("unsafe staging directory")
	}
	entries, e := os.ReadDir(dir)
	if e != nil {
		return nil, e
	}
	if len(entries) == 0 || len(entries) > 32 {
		return nil, errors.New("unexpected file count")
	}
	for _, v := range entries {
		info, e := v.Info()
		if e != nil || !info.Mode().IsRegular() || info.Size() == 0 || !output.MatchString(v.Name()) {
			return nil, errors.New("unsafe or unsupported output")
		}
	}
	var files []string
	for _, v := range entries {
		name := id + strings.TrimPrefix(v.Name(), "media")
		e = ctx.Err()
		if e == nil {
			e = os.Link(filepath.Join(dir, v.Name()), filepath.Join(dest, name))
		}
		if e != nil {
			for _, f := range files {
				os.Remove(filepath.Join(dest, f))
			}
			return nil, e
		}
		files = append(files, name)
	}
	return files, nil
}

var types = map[string]string{
	"video/mp4":        "mp4",
	"video/webm":       "webm",
	"video/quicktime":  "mov",
	"video/x-matroska": "mkv",
	"audio/mpeg":       "mp3",
	"audio/mp4":        "m4a",
	"audio/ogg":        "ogg",
	"audio/wav":        "wav",
	"audio/flac":       "flac",
	"audio/aac":        "aac",
	"audio/webm":       "webm",
}

func (m *Manager) direct(ctx context.Context, dir, raw string) error {
	var f *os.File
	_, e := m.fetch(ctx, raw, 1<<30, func(r safehttp.Response) (io.Writer, error) {
		kind, _, _ := mime.ParseMediaType(r.ContentType)
		ext := types[kind]
		if kind == "application/octet-stream" {
			u, _ := url.Parse(r.FinalURL)
			suffix := strings.ToLower(filepath.Ext(u.Path))
			for _, v := range types {
				if suffix == "."+v {
					ext = v
				}
			}
		}
		if ext == "" || r.Status != 200 {
			return nil, errors.New("expected a direct media response")
		}
		var err error
		f, err = os.OpenFile(filepath.Join(dir, "media."+ext), os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
		return f, err
	})
	if f != nil {
		if err := f.Close(); e == nil {
			e = err
		}
	}
	return e
}

type progressWriter struct {
	line string
	set  func(int)
}

func (p *progressWriter) Write(b []byte) (int, error) {
	for _, c := range b {
		if c == '\n' {
			if s, ok := strings.CutPrefix(p.line, "tb:"); ok {
				n, e := strconv.ParseFloat(strings.TrimSuffix(strings.TrimSpace(s), "%"), 64)
				if e == nil && n >= 0 && n <= 100 {
					p.set(int(n))
				}
			}
			p.line = ""
		} else if len(p.line) < 128 {
			p.line += string(c)
		}
	}
	return len(b), nil
}

func (m *Manager) download(ctx context.Context, r Request, dir string, set func(int)) error {
	// A queued URL may have changed DNS answers since submission.
	if e := safehttp.New().Validate(ctx, r.URL); e != nil {
		return e
	}
	format := presets[r.Preset]
	if !m.ff.Available {
		format = "b"
	}
	args := []string{"--ignore-config", "--no-plugin-dirs", "--no-playlist", "--no-warnings", "--no-overwrites", "--restrict-filenames", "--newline", "--progress-template", "download:tb:%(progress._percent_str)s", "-o", "media.%(ext)s", "-f", format}
	if m.ff.Available {
		args = append(args, "--ffmpeg-location", m.ff.Path)
	} else {
		// Keep yt-dlp from discovering an unapproved executable on its own.
		args = append(args, "--ffmpeg-location", filepath.Join(dir, "no-ffmpeg"))
	}
	if strings.HasPrefix(r.Preset, "audio-") {
		args = append(args, "-x", "--audio-format", strings.TrimPrefix(r.Preset, "audio-"))
	}
	if r.Subtitles {
		args = append(args, "--write-subs", "--sub-format", "vtt/srt")
	}
	cmd := command(ctx, m.yt.Path, append(args, "--", r.URL)...)
	cmd.Dir = dir
	p := &progressWriter{set: set}
	cmd.Stdout = p
	cmd.Stderr = p
	if e := cmd.Run(); e != nil {
		return fmt.Errorf("media download failed: %w", e)
	}
	return nil
}
