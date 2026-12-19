package tools

import (
	"encoding/binary"
	"errors"
	"fmt"
	"net/netip"
	"regexp"
	"strconv"
	"strings"
)

type ParseInput struct{ Input string }

func IPConvert(q ParseInput) (M, error) {
	s := strings.TrimSpace(q.Input)
	ip, err := netip.ParseAddr(s)
	if err != nil {
		n, e := strconv.ParseUint(s, 10, 32)
		if e != nil {
			return nil, errors.New("enter an IPv4, IPv6 or unsigned 32-bit decimal address")
		}
		var a [4]byte
		binary.BigEndian.PutUint32(a[:], uint32(n))
		ip = netip.AddrFrom4(a)
	}
	if ip.Zone() != "" {
		return nil, errors.New("omit the interface zone")
	}
	addr := ip.Unmap()
	scope := "public"
	switch {
	case addr.IsPrivate():
		scope = "private"
	case addr.IsLoopback():
		scope = "loopback"
	case addr.IsMulticast():
		scope = "multicast"
	case addr.IsLinkLocalUnicast():
		scope = "link-local"
	case netip.MustParsePrefix("100.64.0.0/10").Contains(addr):
		scope = "CGNAT"
	case addr.IsUnspecified():
		scope = "unspecified"
	case !addr.IsGlobalUnicast():
		scope = "reserved"
	}
	v6 := netip.AddrFrom16(ip.As16())
	out := M{"canonical": ip.String(), "version": 6, "scope": scope, "expanded": v6.StringExpanded(), "compressed": v6.String()}
	if addr.Is4() {
		a := addr.As4()
		n := binary.BigEndian.Uint32(a[:])
		out["decimal"] = n
		out["hex"] = fmt.Sprintf("0x%08x", n)
		out["binary"] = fmt.Sprintf("%032b", n)
		out["mapped_ipv6"] = v6.String()
		if ip.Is4() {
			out["version"] = 4
			out["ptr"] = fmt.Sprintf("%d.%d.%d.%d.in-addr.arpa", a[3], a[2], a[1], a[0])
			return out, nil
		}
	}
	var ptr strings.Builder
	a := ip.As16()
	for i := 15; i >= 0; i-- {
		fmt.Fprintf(&ptr, "%x.%x.", a[i]&15, a[i]>>4)
	}
	out["ptr"] = ptr.String() + "ip6.arpa"
	return out, nil
}

var uaBot = regexp.MustCompile(`(?i)([\w-]*(?:bot|crawler|spider)[\w-]*)(?:/([\d.]+))?`)

func UserAgent(q ParseInput) (M, error) {
	s := strings.TrimSpace(q.Input)
	if s == "" || len(s) > 8192 {
		return nil, errors.New("enter a User-Agent up to 8192 bytes")
	}
	lower := strings.ToLower(s)
	has := func(part string) bool { return strings.Contains(lower, part) }
	version := func(prefix string) string {
		_, tail, ok := strings.Cut(lower, prefix)
		if !ok {
			return ""
		}
		end := strings.IndexFunc(tail, func(c rune) bool { return (c < '0' || c > '9') && c != '.' && c != '_' })
		if end >= 0 {
			tail = tail[:end]
		}
		return strings.ReplaceAll(tail, "_", ".")
	}
	browser, bv, engine, device := "Unknown", "", "Unknown", "desktop"
	switch {
	case has("ipad") || has("tablet") || has("android") && !has("mobile"):
		device = "tablet"
	case has("mobile") || has("iphone"):
		device = "mobile"
	}
	if bot := uaBot.FindStringSubmatch(s); bot != nil {
		browser, bv, device = bot[1], bot[2], "bot"
	} else {
		for _, rule := range [][3]string{
			{"curl/", "curl", "CLI"},
			{"wget/", "Wget", "CLI"},
			{"python-requests/", "Python Requests", "CLI"},
			{"go-http-client/", "Go HTTP Client", "CLI"},
			{"edgios/", "Edge", "WebKit"},
			{"edga/", "Edge", "Blink"},
			{"edg/", "Edge", "Blink"},
			{"edge/", "Edge", "EdgeHTML"},
			{"opr/", "Opera", "Blink"},
			{"samsungbrowser/", "Samsung Internet", "Blink"},
			{"crios/", "Chrome", "WebKit"},
			{"fxios/", "Firefox", "WebKit"},
			{"firefox/", "Firefox", "Gecko"},
			{"chrome/", "Chrome", "Blink"},
			{"version/", "Safari", "WebKit"},
			{"msie ", "Internet Explorer", "Trident"},
			{"rv:", "Internet Explorer", "Trident"},
		} {
			if rule[0] == "rv:" && !has("trident/") || rule[0] == "version/" && !has("safari/") {
				continue
			}
			if v := version(rule[0]); v != "" {
				browser, bv, engine = rule[1], v, rule[2]
				if engine == "CLI" {
					device = "cli"
					engine = "Unknown"
				}
				break
			}
		}
	}
	osName, ov := "Unknown", ""
	switch {
	case has("windows nt "):
		osName, ov = "Windows", version("windows nt ")
	case has("android"):
		osName, ov = "Android", version("android ")
	case has("iphone") || has("ipad") || has("ipod"):
		osName, ov = "iOS", version("os ")
	case has("mac os x"):
		osName, ov = "macOS", version("mac os x ")
	case has("cros"):
		osName = "ChromeOS"
	case has("linux"):
		osName = "Linux"
	}
	arch := "Unknown"
	switch {
	case has("arm64") || has("aarch64"):
		arch = "arm64"
	case has("arm"):
		arch = "arm"
	case has("x86_64") || has("amd64") || has("win64") || has("x64") || has("wow64"):
		arch = "x86_64"
	case has("i686") || has("x86") || has("i386"):
		arch = "x86"
	}
	return M{"browser": browser, "browser_version": bv, "engine": engine, "os": osName, "os_version": ov, "device_type": device, "arch": arch}, nil
}
