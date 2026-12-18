//go:build windows

package memory

import (
	"fmt"
	"os"
	"runtime"
	"strings"
	"syscall"
	"time"
	"unsafe"
)

const (
	processSetQuota                = 0x0100
	processQueryInformation        = 0x0400
	processQueryLimitedInformation = 0x1000
	processVMRead                  = 0x0010
)

var (
	kernel32                 = syscall.NewLazyDLL("kernel32.dll")
	psapi                    = syscall.NewLazyDLL("psapi.dll")
	procGlobalMemoryStatusEx = kernel32.NewProc("GlobalMemoryStatusEx")
	procGetProcessMemoryInfo = psapi.NewProc("GetProcessMemoryInfo")
	procEmptyWorkingSet      = psapi.NewProc("EmptyWorkingSet")
)

type memoryStatusEx struct {
	Length               uint32
	MemoryLoad           uint32
	TotalPhys            uint64
	AvailPhys            uint64
	TotalPageFile        uint64
	AvailPageFile        uint64
	TotalVirtual         uint64
	AvailVirtual         uint64
	AvailExtendedVirtual uint64
}

type processMemoryCounters struct {
	CB                         uint32
	PageFaultCount             uint32
	PeakWorkingSetSize         uintptr
	WorkingSetSize             uintptr
	QuotaPeakPagedPoolUsage    uintptr
	QuotaPagedPoolUsage        uintptr
	QuotaPeakNonPagedPoolUsage uintptr
	QuotaNonPagedPoolUsage     uintptr
	PagefileUsage              uintptr
	PeakPagefileUsage          uintptr
}

type nativeOps struct{}

type winProc struct {
	pid  uint32
	name string
}

func enumWindowsProcesses() ([]winProc, error) {
	h, err := syscall.CreateToolhelp32Snapshot(syscall.TH32CS_SNAPPROCESS, 0)
	if err != nil {
		return nil, err
	}
	defer syscall.CloseHandle(h)

	var pe syscall.ProcessEntry32
	pe.Size = uint32(unsafe.Sizeof(pe))
	if err := syscall.Process32First(h, &pe); err != nil {
		return nil, err
	}
	var out []winProc
	for {
		out = append(out, winProc{
			pid:  pe.ProcessID,
			name: syscall.UTF16ToString(pe.ExeFile[:]),
		})
		if err := syscall.Process32Next(h, &pe); err != nil {
			break
		}
	}
	return out, nil
}

func (nativeOps) TempDir() string { return os.TempDir() }

func (nativeOps) TrimSelf() string {
	h, err := syscall.GetCurrentProcess()
	if err != nil {
		return ""
	}
	_, _, _ = procEmptyWorkingSet.Call(uintptr(h))
	return ""
}

func (nativeOps) DropCaches(_ int, _ bool) (bool, string) {
	return false, "drop_caches is Linux-only; on Windows use working-set trim"
}

func (nativeOps) TrimProcesses(exclude []string, dryRun bool) (trimmed, skipped int, note string) {
	excl := map[string]bool{}
	for _, name := range exclude {
		if k := strings.ToLower(strings.TrimSpace(name)); k != "" {
			excl[k] = true
		}
	}
	selfPID := uint32(os.Getpid())
	entries, err := enumWindowsProcesses()
	if err != nil {
		return 0, 0, "process enumeration failed: " + err.Error()
	}
	for _, e := range entries {
		if e.pid == 0 || e.pid == 4 || e.pid == selfPID {
			skipped++
			continue
		}
		if excl[strings.ToLower(e.name)] {
			skipped++
			continue
		}
		h, err := syscall.OpenProcess(processSetQuota|processQueryLimitedInformation, false, e.pid)
		if err != nil {
			skipped++
			continue
		}
		if dryRun {
			trimmed++
			_ = syscall.CloseHandle(h)
			continue
		}
		ok, _, _ := procEmptyWorkingSet.Call(uintptr(h))
		_ = syscall.CloseHandle(h)
		if ok != 0 {
			trimmed++
		} else {
			skipped++
		}
	}
	if dryRun {
		note = fmt.Sprintf("dry run: %d accessible user processes eligible for working-set trim (%d protected/excluded)", trimmed, skipped)
	}
	return trimmed, skipped, note
}

func (nativeOps) Snapshot(topN int) Snapshot {
	snap := Snapshot{
		Timestamp: time.Now(),
		OS:        runtime.GOOS,
		Capabilities: Caps{
			CanTrimProcesses: true,
			CanDropCaches:    false,
			CanCleanTemp:     true,
			TempDir:          os.TempDir(),
			PrivilegeNote:    "Trims working sets of accessible user processes via Windows EmptyWorkingSet; protected system services are skipped.",
		},
	}
	fillRuntimeStats(&snap)

	if h, err := syscall.GetCurrentProcess(); err == nil {
		snap.ProcessRSSBytes = queryProcessRSS(h)
	}

	var ms memoryStatusEx
	ms.Length = uint32(unsafe.Sizeof(ms))
	if ok, _, _ := procGlobalMemoryStatusEx.Call(uintptr(unsafe.Pointer(&ms))); ok != 0 {
		snap.TotalBytes = ms.TotalPhys
		snap.AvailableBytes = ms.AvailPhys
		if ms.TotalPhys >= ms.AvailPhys {
			snap.UsedBytes = ms.TotalPhys - ms.AvailPhys
		}
		if ms.TotalPhys > 0 {
			snap.UsedPercent = round1(100 * float64(snap.UsedBytes) / float64(ms.TotalPhys))
		}
		if ms.TotalPageFile >= ms.TotalPhys {
			snap.SwapTotalBytes = ms.TotalPageFile - ms.TotalPhys
		}
		if ms.TotalPageFile >= ms.AvailPageFile {
			commitUsed := ms.TotalPageFile - ms.AvailPageFile
			if commitUsed > snap.UsedBytes {
				snap.SwapUsedBytes = commitUsed - snap.UsedBytes
			}
		}
	} else {
		snap.HostMetricsUnknown = true
	}

	snap.TopProcesses = windowsTopProcesses(snap.TotalBytes, topN)
	return snap
}

func queryProcessRSS(h syscall.Handle) uint64 {
	var pmc processMemoryCounters
	pmc.CB = uint32(unsafe.Sizeof(pmc))
	ok, _, _ := procGetProcessMemoryInfo.Call(uintptr(h), uintptr(unsafe.Pointer(&pmc)), uintptr(pmc.CB))
	if ok == 0 {
		return 0
	}
	return uint64(pmc.WorkingSetSize)
}

func windowsTopProcesses(total uint64, limit int) []Process {
	entries, err := enumWindowsProcesses()
	if err != nil {
		return nil
	}
	var procs []Process
	for _, e := range entries {
		if e.pid == 0 {
			continue
		}
		h, err := syscall.OpenProcess(processQueryLimitedInformation|processVMRead, false, e.pid)
		if err != nil {
			h, err = syscall.OpenProcess(processQueryInformation|processVMRead, false, e.pid)
			if err != nil {
				continue
			}
		}
		rss := queryProcessRSS(h)
		_ = syscall.CloseHandle(h)
		if rss > 0 {
			procs = append(procs, Process{PID: int(e.pid), Name: e.name, RSS: rss})
		}
	}
	return topProcessesByRSS(procs, total, limit)
}

func sameOwner(_ os.FileInfo) bool { return true }
