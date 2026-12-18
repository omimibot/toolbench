package media

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
)

type TranscodeRequest struct{ Input, Preset, Start, End string }

var transcodes = map[string][]string{
	"audio-mp3":  {"-vn", "-c:a", "libmp3lame", "media.mp3"},
	"audio-m4a":  {"-vn", "-c:a", "aac", "media.m4a"},
	"audio-wav":  {"-vn", "-c:a", "pcm_s16le", "media.wav"},
	"video-720p": {"-vf", "scale=-2:720", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "media.mp4"},
	"video-480p": {"-vf", "scale=-2:480", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "media.mp4"},
	"gif":        {"-an", "-vf", "fps=12,scale=480:-1", "media.gif"},
}
var timestamp = regexp.MustCompile(`^([0-9]{1,9}|[0-9]{2}:[0-5][0-9]:[0-5][0-9])(\.[0-9]{1,6})?$`)

func seconds(s string) (float64, error) {
	if s == "" {
		return 0, nil
	}
	if !timestamp.MatchString(s) {
		return 0, errors.New("expected HH:MM:SS or seconds")
	}
	var n float64
	for _, part := range strings.Split(s, ":") {
		v, _ := strconv.ParseFloat(part, 64)
		n = n*60 + v
	}
	return n, nil
}

func localFile(path string) error {
	if !filepath.IsAbs(path) || strings.HasPrefix(filepath.ToSlash(path), "//") || strings.Contains(strings.TrimPrefix(path, filepath.VolumeName(path)), ":") {
		return errors.New("use an absolute local path")
	}
	st, e := os.Lstat(path)
	if e != nil || !st.Mode().IsRegular() {
		return errors.New("expected a regular local file, without symlinks")
	}
	return nil
}

func (m *Manager) Transcode(q TranscodeRequest) (Job, error) {
	if transcodes[q.Preset] == nil {
		return Job{}, errors.New("unknown transcode preset")
	}
	if e := localFile(q.Input); e != nil {
		return Job{}, e
	}
	start, e := seconds(q.Start)
	if e != nil {
		return Job{}, e
	}
	end, e := seconds(q.End)
	if e != nil {
		return Job{}, e
	}
	if q.End != "" && end <= start {
		return Job{}, errors.New("end must follow start")
	}
	m.discover()
	if !m.ff.Available {
		return Job{}, errors.New("ffmpeg unavailable")
	}
	return m.enqueue(Request{Preset: q.Preset}, &q)
}

func (m *Manager) transcode(ctx context.Context, dir string, q TranscodeRequest) error {
	if e := localFile(q.Input); e != nil {
		return e
	}
	// Exclude network protocols, playlists, concat scripts and image sequences.
	args := []string{"-nostdin", "-n", "-protocol_whitelist", "file", "-format_whitelist", "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,ogg,wav,flac,mp3,aac,mpeg,mpegts,gif,asf,flv", "-i", q.Input}
	if q.Start != "" {
		args = append(args, "-ss", q.Start)
	}
	if q.End != "" {
		args = append(args, "-to", q.End)
	}
	cmd := command(ctx, m.ff.Path, append(args, transcodes[q.Preset]...)...)
	cmd.Dir = dir
	if e := cmd.Run(); e != nil {
		return fmt.Errorf("ffmpeg conversion failed: %w", e)
	}
	return nil
}
