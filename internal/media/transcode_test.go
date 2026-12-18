package media

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestTranscode(t *testing.T) {
	path := helper(t, `if [ "$1" = -version ]; then echo ffmpeg; exit; fi
printf '%s\n' "$@" > "$ARGV"
for last do :; done
echo result > "$last"`)
	if e := os.Rename(path, filepath.Join(filepath.Dir(path), "ffmpeg")); e != nil {
		t.Fatal(e)
	}
	m := New(t.TempDir())
	defer m.Close()
	input := filepath.Join(m.dir, "-i weird name.mp4")
	t.Setenv("ARGV", input+".args")
	if e := os.WriteFile(input, []byte("test"), 0600); e != nil {
		t.Fatal(e)
	}
	if e := os.Symlink(input, input+".link"); e != nil {
		t.Fatal(e)
	}
	for _, q := range []TranscodeRequest{{input + ".link", "gif", "", ""}, {input, "-y", "", ""}, {input, "gif", "2", "1"}, {input, "gif", "-i", ""}, {input, "gif", "00:61:00", ""}, {m.dir, "gif", "", ""}} {
		if _, e := m.Transcode(q); e == nil {
			t.Fatal(q)
		}
	}
	for preset, args := range transcodes {
		j, e := m.Transcode(TranscodeRequest{input, preset, "00:00:01", "2.5"})
		if e != nil {
			t.Fatal(e)
		}
		done := waitFor(t, m, func(j Job) bool { return j.State != "running" })
		if done.State != "done" || done.Files[0] != j.ID+filepath.Ext(args[len(args)-1]) {
			t.Fatal(done)
		}
		b, _ := os.ReadFile(input + ".args")
		if !strings.Contains(string(b), "-i\n"+input+"\n-ss\n00:00:01\n-to\n2.5\n") {
			t.Fatal(string(b))
		}
	}
}
