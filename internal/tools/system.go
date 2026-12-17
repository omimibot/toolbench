package tools

import (
	"encoding/hex"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"sort"
	"strconv"
	"strings"
)

func System() M {
	var mem runtime.MemStats
	runtime.ReadMemStats(&mem)
	host, _ := os.Hostname()
	cwd, _ := os.Getwd()
	bins := map[string]bool{}
	for _, k := range strings.Fields("reproof unpackguard ignoreproof dupsweep siftlog waitkit ctfkit") {
		_, e := exec.LookPath(k)
		bins[k] = e == nil
	}
	rss, disks := stats(cwd)
	return M{"hostname": host, "os": runtime.GOOS, "arch": runtime.GOARCH, "cpus": runtime.NumCPU(), "go": runtime.Version(), "cwd": cwd, "heap": mem.Alloc, "rss": rss, "disks": disks, "tools": bins}
}

type Port struct {
	Protocol, Address, Process string
	Port, PID                  int
}

func netstat(s string) []Port {
	var p []Port
	for _, l := range strings.Split(s, "\n") {
		f := strings.Fields(l)
		if len(f) < 4 || !(f[0] == "TCP" && len(f) >= 5 && f[3] == "LISTENING" || f[0] == "UDP") {
			continue
		}
		a, b, e := net.SplitHostPort(f[1])
		n, err := strconv.Atoi(b)
		if e != nil || err != nil {
			continue
		}
		pid, _ := strconv.Atoi(f[len(f)-1])
		p = append(p, Port{f[0], a, "", n, pid})
	}
	return p
}

func linuxPorts() []Port {
	var p []Port
	indices := map[string]int{}
	for _, proto := range strings.Fields("tcp tcp6 udp udp6") {
		data, _ := os.ReadFile("/proc/net/" + proto)
		for _, line := range strings.Split(string(data), "\n") {
			f := strings.Fields(line)
			if len(f) < 10 || !(f[3] == "0A" && proto[0] == 't' || f[3] == "07" && proto[0] == 'u') {
				continue
			}
			a, b, _ := strings.Cut(f[1], ":")
			ip, e := hex.DecodeString(a)
			if e != nil || len(ip)%4 != 0 {
				continue
			}
			for j := 0; j < len(ip); j += 4 {
				ip[j], ip[j+1], ip[j+2], ip[j+3] = ip[j+3], ip[j+2], ip[j+1], ip[j]
			}
			n, _ := strconv.ParseUint(b, 16, 16)
			indices["socket:["+f[9]+"]"] = len(p)
			p = append(p, Port{strings.ToUpper(proto[:3]), net.IP(ip).String(), "", int(n), 0})
		}
	}
	dirs, _ := filepath.Glob("/proc/[0-9]*/fd")
	for _, dir := range dirs {
		entries, _ := os.ReadDir(dir)
		for _, entry := range entries {
			link, _ := os.Readlink(filepath.Join(dir, entry.Name()))
			if i, ok := indices[link]; ok {
				pid := filepath.Dir(dir)
				p[i].PID, _ = strconv.Atoi(filepath.Base(pid))
				name, _ := os.ReadFile(filepath.Join(pid, "comm"))
				p[i].Process = strings.TrimSpace(string(name))
			}
		}
	}
	return p
}

func Ports() M {
	var p []Port
	switch runtime.GOOS {
	case "linux":
		p = linuxPorts()
	case "windows":
		b, _ := exec.Command("netstat", "-ano").Output()
		p = netstat(string(b))
	}
	sort.Slice(p, func(i, j int) bool { return p[i].Port < p[j].Port })
	return M{"ports": append([]Port{}, p...)}
}
