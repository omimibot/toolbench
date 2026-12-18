//go:build !linux && !windows

package memory

import (
	"os"
	"runtime"
	"time"
)

type nativeOps struct{}

func (nativeOps) TempDir() string { return os.TempDir() }

func (nativeOps) TrimSelf() string { return "" }

func (nativeOps) TrimProcesses(_ []string, _ bool) (int, int, string) {
	return 0, 0, "working-set trim is only supported on Windows"
}

func (nativeOps) DropCaches(_ int, _ bool) (bool, string) {
	return false, "drop_caches is only supported on Linux"
}

func (nativeOps) Snapshot(_ int) Snapshot {
	snap := Snapshot{
		Timestamp:          time.Now(),
		OS:                 runtime.GOOS,
		HostMetricsUnknown: true,
		Capabilities: Caps{
			CanCleanTemp:  true,
			TempDir:       os.TempDir(),
			PrivilegeNote: "Host RAM metrics are available on Linux and Windows; runtime GC and stale temp cleanup remain available.",
		},
	}
	fillRuntimeStats(&snap)
	return snap
}

func sameOwner(_ os.FileInfo) bool { return true }
