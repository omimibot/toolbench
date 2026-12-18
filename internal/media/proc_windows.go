//go:build windows

package media

import (
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"time"
)

func tree(cmd *exec.Cmd) {
	cmd.Cancel = func() error {
		ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
		defer cancel()
		kill := filepath.Join(os.Getenv("SystemRoot"), "System32", "taskkill.exe")
		if filepath.IsAbs(kill) && exec.CommandContext(ctx, kill, "/PID", strconv.Itoa(cmd.Process.Pid), "/T", "/F").Run() == nil {
			return nil
		}
		return cmd.Process.Kill()
	}
}
