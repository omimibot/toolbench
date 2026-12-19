package media

import (
	"context"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"

	"github.com/omimibot/toolbench/internal/safehttp"
)

const testURL = "https://8.8.8.8/video?x=--exec&test=1"

func helper(t *testing.T, script string) string {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip("uses a POSIX shell fixture")
	}
	dir := t.TempDir()
	path := filepath.Join(dir, "yt-dlp")
	if e := os.WriteFile(path, []byte("#!/bin/sh\n"+script), 0700); e != nil {
		t.Fatal(e)
	}
	t.Setenv("PATH", dir+string(os.PathListSeparator)+os.Getenv("PATH"))
	return path
}

func TestProbe(t *testing.T) {
	args := filepath.Join(t.TempDir(), "args")
	t.Setenv("ARGV", args)
	helper(t, `printf '%s\n' "$@" > "$ARGV"
echo '{"title":"../../bad.exe","uploader":"user","duration":3.25,"extractor":"test","formats":[{"format_id":"1","vcodec":"vp9"},{"format_id":"2","has_drm":true}],"subtitles":{"en":[{"ext":"vtt","url":"sensitive"}]}}'`)
	info, e := Probe(context.Background(), testURL)
	if e != nil || len(info.Formats) != 1 || info.Title != "../../bad.exe" || info.Subtitles["en"][0].Ext != "vtt" {
		t.Fatal(info, e)
	}
	b, e := os.ReadFile(args)
	if e != nil || string(b) != "--ignore-config\n--no-plugin-dirs\n--no-playlist\n--skip-download\n--dump-single-json\n--no-warnings\n--\n"+testURL+"\n" {
		t.Fatal(string(b))
	}
	if _, e = capture(context.Background(), find("yt-dlp"), 10, "--version"); e == nil {
		t.Fatal("unbounded capture")
	}
	helper(t, `echo '{"has_drm":true}'`)
	if _, e = Probe(context.Background(), testURL); e == nil {
		t.Fatal("DRM accepted")
	}
}

func fixture(t *testing.T) *Manager {
	m := New(t.TempDir())
	m.once.Do(func() {
		m.yt = Tool{Path: find("yt-dlp"), Available: true}
		m.ff = Tool{Path: "/trusted/ffmpeg", Available: true}
	})
	t.Cleanup(m.Close)
	return m
}

func waitFor(t *testing.T, m *Manager, ready func(Job) bool) Job {
	t.Helper()
	for deadline := time.Now().Add(4 * time.Second); time.Now().Before(deadline); {
		j := m.Status()["jobs"].([]Job)[0]
		if ready(j) {
			return j
		}
		time.Sleep(10 * time.Millisecond)
	}
	t.Fatal(m.Status())
	return Job{}
}

func TestDownload(t *testing.T) {
	helper(t, `echo 'tb: 35.2%'
printf '%s\n' "$@" > "$ARGV"
echo data > media.mp3
echo subs > media.en.vtt`)
	m := fixture(t)
	t.Setenv("ARGV", filepath.Join(m.dir, "args"))
	j, e := m.Start(context.Background(), Request{testURL, "audio-mp3", true})
	if e != nil {
		t.Fatal(e)
	}
	done := waitFor(t, m, func(j Job) bool { return j.State != "running" })
	if done.State != "done" || len(done.Files) != 2 {
		t.Fatal(done)
	}
	b, _ := os.ReadFile(os.Getenv("ARGV"))
	if !strings.HasSuffix(string(b), "--\n"+testURL+"\n") || !strings.Contains(string(b), "media.%(ext)s") || !strings.Contains(string(b), "--audio-format\nmp3") || !strings.Contains(string(b), "--write-subs") {
		t.Fatal(string(b))
	}
	if b, e := os.ReadFile(filepath.Join(m.dir, j.ID+".mp3")); e != nil || string(b) != "data\n" {
		t.Fatal(e)
	}
}

func TestCancel(t *testing.T) {
	helper(t, `echo 'tb: 42.5%'
sleep 30 &
wait`)
	m := fixture(t)
	j, e := m.Start(context.Background(), Request{testURL, "best", false})
	if e != nil {
		t.Fatal(e)
	}
	waitFor(t, m, func(j Job) bool { return j.Progress == 42 })
	if e = m.Cancel(j.ID); e != nil {
		t.Fatal(e)
	}
	waitFor(t, m, func(j Job) bool { return j.State == "canceled" })
}

func TestDirect(t *testing.T) {
	m := fixture(t)
	m.fetch = func(ctx context.Context, raw string, n int64, open func(safehttp.Response) (io.Writer, error)) (safehttp.Response, error) {
		if raw != testURL || n != 1<<30 {
			t.Error(raw, n)
		}
		r := safehttp.Response{Status: 200, ContentType: "video/mp4", FinalURL: raw}
		w, e := open(r)
		if e == nil {
			_, e = io.WriteString(w, "movie")
		}
		return r, e
	}
	j, e := m.Start(context.Background(), Request{testURL, "direct", false})
	if e != nil {
		t.Fatal(e)
	}
	waitFor(t, m, func(j Job) bool { return j.State == "done" })
	b, e := os.ReadFile(filepath.Join(m.dir, j.ID+".mp4"))
	if e != nil || string(b) != "movie" {
		t.Fatal(e)
	}
	for _, r := range []Request{{testURL, "--exec", false}, {testURL, "direct", true}, {"http://127.0.0.1", "direct", false}} {
		if _, e = m.Start(context.Background(), r); e == nil {
			t.Fatal(r)
		}
	}
}

func TestQueue(t *testing.T) {
	m := fixture(t)
	m.fetch = func(ctx context.Context, _ string, _ int64, _ func(safehttp.Response) (io.Writer, error)) (safehttp.Response, error) {
		<-ctx.Done()
		return safehttp.Response{}, ctx.Err()
	}
	r := Request{testURL, "direct", false}
	var last Job
	for i := 0; i < 12; i++ {
		j, e := m.Start(context.Background(), r)
		if e != nil || (i < 2) != (j.State == "running") {
			t.Fatal(i, j, e)
		}
		last = j
	}
	if _, e := m.Start(context.Background(), r); e == nil {
		t.Fatal("queue overflow")
	}
	if e := m.Cancel(last.ID); e != nil {
		t.Fatal(e)
	}
	if m.Status()["jobs"].([]Job)[0].State != "canceled" {
		t.Fatal("queued job still active")
	}
}

func TestContainment(t *testing.T) {
	dir, dest := t.TempDir(), t.TempDir()
	src := filepath.Join(dir, "media.mp4")
	dst := filepath.Join(dest, "id.mp4")
	for _, name := range []string{src, dst, filepath.Join(dir, "media.exe")} {
		if e := os.WriteFile(name, []byte(name), 0600); e != nil {
			t.Fatal(e)
		}
	}
	check := func() {
		if _, e := publish(context.Background(), dir, dest, "id"); e == nil {
			t.Fatal("published unsafe output")
		}
	}
	check()
	os.Remove(filepath.Join(dir, "media.exe"))
	check()
	if b, _ := os.ReadFile(dst); string(b) != dst {
		t.Fatal("overwritten")
	}
	os.Remove(src)
	if os.Symlink(dst, src) == nil {
		os.Remove(dst)
		check()
	}
}

func TestDiscovery(t *testing.T) {
	path := helper(t, `echo 2026.01.02`)
	got := discover(context.Background(), "yt-dlp")
	if !got.Available || got.Path != path || got.Version != "2026.01.02" {
		t.Fatalf("%+v", got)
	}
	dir, e := filepath.Rel(mustCWD(t), filepath.Dir(path))
	if e != nil {
		t.Fatal(e)
	}
	t.Setenv("PATH", dir)
	if find("yt-dlp") != "" {
		t.Fatal("relative executable accepted")
	}
	helper(t, "exit 1")
	if discover(context.Background(), "yt-dlp").Available {
		t.Fatal("failed version command reported as available")
	}
}

func mustCWD(t *testing.T) string {
	t.Helper()
	cwd, e := os.Getwd()
	if e != nil {
		t.Fatal(e)
	}
	return cwd
}

func TestRejectSymlinkStage(t *testing.T) {
	m := fixture(t)
	target := t.TempDir()
	if e := os.Symlink(target, filepath.Join(m.dir, ".staging")); e != nil {
		t.Skip(e)
	}
	if _, e := m.Start(context.Background(), Request{testURL, "direct", false}); e != nil {
		t.Fatal(e)
	}
	waitFor(t, m, func(j Job) bool { return j.State == "failed" })
	if files, e := os.ReadDir(target); e != nil || len(files) > 0 {
		t.Fatal(files, e)
	}
}

func TestCloseQueued(t *testing.T) {
	m := New(t.TempDir())
	m.active = 2
	if _, e := m.enqueue(Request{URL: testURL}, &TranscodeRequest{}); e != nil {
		t.Fatal(e)
	}
	m.Close()
	if w := m.jobs[0]; w.State != "canceled" || w.req.URL != "" || w.local != nil || w.ctx.Err() == nil {
		t.Fatal("queued data retained")
	}
}
