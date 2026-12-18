//go:build !linux && !windows

package pin

import (
	"errors"
	"os/exec"
)

func Capabilities() Status {
	return Status{false, "Try Document Picture-in-Picture in a supporting browser."}
}

func show(string, []byte, int, string) error        { return errors.New(Capabilities().Message) }
func command(string, string, int, string) *exec.Cmd { return nil }
