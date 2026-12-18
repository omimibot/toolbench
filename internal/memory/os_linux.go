//go:build linux

package memory

import (
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"syscall"
	"time"
)

type nativeOps struct{}

func (nativeOps) TempDir() string { return os.TempDir() }

func (nativeOps) TrimSelf() string { return "" }

func (nativeOps) TrimProcesses(_ []string, _ bool) (int, int, string) {
	return 0, 0, "working-set trim is Windows-only; on Linux use runtime GC or privileged drop_caches"
}

func (nativeOps) DropCaches(level int, dryRun bool) (bool, string) {
	if level < 1 || level > 3 {
		level = 1
	}
	if dryRun {
		if canDropCaches() {
			return false, fmt.Sprintf("dry run: would sync and write %d to /proc/sys/vm/drop_caches", level)
		}
		return false, fmt.Sprintf("dry run: /proc/sys/vm/drop_caches requires root/CAP_SYS_ADMIN (manual: sync && echo %d | sudo tee /proc/sys/vm/drop_caches)", level)
	}
	syscall.Sync()
	err := os.WriteFile("/proc/sys/vm/drop_caches", []byte(strconv.Itoa(level)+"\n"), 0o200)
	if err != nil {
		return false, fmt.Sprintf("drop_caches requires root/CAP_SYS_ADMIN (%v); manual command: sync && echo %d | sudo tee /proc/sys/vm/drop_caches", err, level)
	}
	return true, ""
}

func canDropCaches() bool {
	if os.Geteuid() != 0 {
		return false
	}
	f, err := os.OpenFile("/proc/sys/vm/drop_caches", os.O_WRONLY, 0)
	if err != nil {
		return false
	}
	_ = f.Close()
	return true
}

func (nativeOps) Snapshot(topN int) Snapshot {
	snap := Snapshot{
		Timestamp: time.Now(),
		OS:        runtime.GOOS,
		Capabilities: Caps{
			CanTrimProcesses: false,
			CanDropCaches:    canDropCaches(),
			CanCleanTemp:     true,
			TempDir:          os.TempDir(),
		},
	}
	if !snap.Capabilities.CanDropCaches {
		snap.Capabilities.PrivilegeNote = "Kernel page-cache drop requires root or CAP_SYS_ADMIN; runtime GC and stale temp cleanup work without elevation."
	}
	fillRuntimeStats(&snap)

	if b, err := os.ReadFile("/proc/self/statm"); err == nil {
		if f := strings.Fields(string(b)); len(f) > 1 {
			if pages, err := strconv.ParseUint(f[1], 10, 64); err == nil {
				snap.ProcessRSSBytes = pages * uint64(os.Getpagesize())
			}
		}
	}

	if b, err := os.ReadFile("/proc/meminfo"); err == nil {
		parseMemInfo(string(b), &snap)
	} else {
		snap.HostMetricsUnknown = true
	}

	if b, err := os.ReadFile("/proc/pressure/memory"); err == nil {
		snap.PSISomeAvg10, snap.PSIFullAvg10 = parsePSI(string(b))
	}

	snap.TopProcesses = linuxTopProcesses(snap.TotalBytes, topN)
	return snap
}

func parseMemInfo(raw string, snap *Snapshot) {
	vals := map[string]uint64{}
	for _, line := range strings.Split(raw, "\n") {
		k, rest, ok := strings.Cut(line, ":")
		if !ok {
			continue
		}
		f := strings.Fields(rest)
		if len(f) == 0 {
			continue
		}
		n, err := strconv.ParseUint(f[0], 10, 64)
		if err != nil {
			continue
		}
		if len(f) > 1 && strings.EqualFold(f[1], "kB") {
			n *= 1024
		}
		vals[strings.TrimSpace(k)] = n
	}
	snap.TotalBytes = vals["MemTotal"]
	snap.FreeBytes = vals["MemFree"]
	snap.BuffersBytes = vals["Buffers"]
	snap.CachedBytes = vals["Cached"]
	snap.ReclaimableBytes = vals["SReclaimable"]
	if avail, ok := vals["MemAvailable"]; ok {
		snap.AvailableBytes = avail
	} else {
		snap.AvailableBytes = snap.FreeBytes + snap.BuffersBytes + snap.CachedBytes + snap.ReclaimableBytes
		if snap.AvailableBytes > snap.TotalBytes {
			snap.AvailableBytes = snap.TotalBytes
		}
	}
	if snap.TotalBytes >= snap.AvailableBytes {
		snap.UsedBytes = snap.TotalBytes - snap.AvailableBytes
	}
	if snap.TotalBytes > 0 {
		snap.UsedPercent = round1(100 * float64(snap.UsedBytes) / float64(snap.TotalBytes))
	}
	snap.SwapTotalBytes = vals["SwapTotal"]
	if snap.SwapTotalBytes >= vals["SwapFree"] {
		snap.SwapUsedBytes = snap.SwapTotalBytes - vals["SwapFree"]
	}
}

func parsePSI(raw string) (someAvg10, fullAvg10 float64) {
	for _, line := range strings.Split(raw, "\n") {
		fields := strings.Fields(line)
		if len(fields) < 2 {
			continue
		}
		for _, tok := range fields[1:] {
			if k, v, ok := strings.Cut(tok, "="); ok && k == "avg10" {
				if val, err := strconv.ParseFloat(v, 64); err == nil {
					switch fields[0] {
					case "some":
						someAvg10 = val
					case "full":
						fullAvg10 = val
					}
				}
			}
		}
	}
	return someAvg10, fullAvg10
}

func linuxTopProcesses(total uint64, limit int) []Process {
	entries, err := os.ReadDir("/proc")
	if err != nil {
		return nil
	}
	var procs []Process
	for _, entry := range entries {
		if !entry.IsDir() {
			continue
		}
		pid, err := strconv.Atoi(entry.Name())
		if err != nil || pid <= 0 {
			continue
		}
		b, err := os.ReadFile(filepath.Join("/proc", entry.Name(), "status"))
		if err != nil {
			continue
		}
		var name string
		var rss uint64
		for _, line := range strings.Split(string(b), "\n") {
			if strings.HasPrefix(line, "Name:") {
				name = strings.TrimSpace(strings.TrimPrefix(line, "Name:"))
			} else if strings.HasPrefix(line, "VmRSS:") {
				f := strings.Fields(strings.TrimPrefix(line, "VmRSS:"))
				if len(f) > 0 {
					if kb, err := strconv.ParseUint(f[0], 10, 64); err == nil {
						rss = kb * 1024
					}
				}
			}
			if name != "" && rss > 0 {
				break
			}
		}
		if rss > 0 {
			procs = append(procs, Process{PID: pid, Name: name, RSS: rss})
		}
	}
	return topProcessesByRSS(procs, total, limit)
}

func sameOwner(info os.FileInfo) bool {
	st, ok := info.Sys().(*syscall.Stat_t)
	if !ok {
		return true
	}
	return int(st.Uid) == os.Getuid()
}
