package tools

import (
	"os"
	"strconv"
	"strings"
	"syscall"
)

func stats(cwd string) (uint64, []M) {
	var rss uint64
	b, _ := os.ReadFile("/proc/self/statm")
	if f := strings.Fields(string(b)); len(f) > 1 {
		n, _ := strconv.ParseUint(f[1], 10, 64)
		rss = n * uint64(os.Getpagesize())
	}
	paths := []string{"/", cwd}
	b, _ = os.ReadFile("/proc/mounts")
	for _, line := range strings.Split(string(b), "\n") {
		if f := strings.Fields(line); len(f) > 2 && strings.HasPrefix(f[0], "/dev/") {
			paths = append(paths, strings.ReplaceAll(f[1], "\\040", " "))
		}
	}
	var disks []M
	seen := map[syscall.Fsid]bool{}
	for _, path := range paths {
		var s syscall.Statfs_t
		if syscall.Statfs(path, &s) == nil && !seen[s.Fsid] {
			seen[s.Fsid] = true
			disks = append(disks, M{"path": path, "total": s.Blocks * uint64(s.Bsize), "available": s.Bavail * uint64(s.Bsize)})
		}
	}
	return rss, disks
}
