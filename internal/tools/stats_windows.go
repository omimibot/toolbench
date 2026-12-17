package tools

import (
	"syscall"
	"unsafe"
)

func stats(_ string) (uint64, []M) {
	k := syscall.NewLazyDLL("kernel32.dll")
	proc, _ := syscall.GetCurrentProcess()
	var counters struct {
		Size, Faults uint32
		Peak, RSS    uintptr
		Other        [6]uintptr
	}
	size := unsafe.Sizeof(counters)
	counters.Size = uint32(size)
	syscall.NewLazyDLL("psapi.dll").NewProc("GetProcessMemoryInfo").Call(uintptr(proc), uintptr(unsafe.Pointer(&counters)), size)
	var disks []M
	for c := 'A'; c <= 'Z'; c++ {
		path := string(c) + ":\\"
		p, _ := syscall.UTF16PtrFromString(path)
		kind, _, _ := k.NewProc("GetDriveTypeW").Call(uintptr(unsafe.Pointer(p)))
		if kind != 3 {
			continue
		}
		var free, total uint64
		ok, _, _ := k.NewProc("GetDiskFreeSpaceExW").Call(uintptr(unsafe.Pointer(p)), uintptr(unsafe.Pointer(&free)), uintptr(unsafe.Pointer(&total)), 0)
		if ok != 0 {
			disks = append(disks, M{"path": path, "total": total, "available": free})
		}
	}
	return uint64(counters.RSS), disks
}
