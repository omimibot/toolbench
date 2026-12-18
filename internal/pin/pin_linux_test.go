//go:build linux

package pin

import (
	"os/exec"
	"strings"
	"testing"
)

func TestTkArguments(t *testing.T) {
	path, title := "/tmp/a b.png", "title ');exit()"
	cmd := command("", path, 77, title)
	if strings.Contains(script, title) || strings.Contains(script, path) || cmd.Args[4] != path || cmd.Args[5] != "77" || cmd.Args[6] != title {
		t.Fatal(cmd.Args)
	}
	if _, err := exec.LookPath("python3"); err == nil {
		if err := exec.Command("python3", "-I", "-c", "import sys; compile(sys.argv[1], '<pin>', 'exec')", script).Run(); err != nil {
			t.Fatal(err)
		}
	}
	t.Setenv("DISPLAY", ":1")
	t.Setenv("PATH", t.TempDir())
	if Capabilities().Native {
		t.Fatal("reported support without python")
	}
}
