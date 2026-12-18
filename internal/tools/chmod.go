package tools

import (
	"errors"
	"fmt"
	"strconv"
	"strings"
)

type ModeInput struct {
	Input, Umask string
	Bits         map[string]bool
}

var permissions = []string{"owner_read", "owner_write", "owner_execute", "group_read", "group_write", "group_execute", "other_read", "other_write", "other_execute", "setuid", "setgid", "sticky"}
var badMode = errors.New("enter three or four octal digits or rwxr-xr-x permissions")

func parseMode(s string) (int, error) {
	if len(s) == 3 || len(s) == 4 {
		n, e := strconv.ParseUint(s, 8, 12)
		if e != nil {
			return 0, badMode
		}
		return int(n), nil
	}
	if len(s) == 10 && strings.ContainsRune("-dlcbps", rune(s[0])) {
		s = s[1:]
	}
	if len(s) != 9 {
		return 0, badMode
	}
	n := 0
	for i, c := range s {
		if c == '-' {
			continue
		}
		if i%3 == 2 && (c == rune("sst"[i/3]) || c == rune("SST"[i/3])) {
			n |= 04000 >> (i / 3)
			if c < 'a' {
				continue
			}
		} else if c != rune("rwx"[i%3]) {
			return 0, badMode
		}
		n |= 0400 >> i
	}
	return n, nil
}

func permissionBit(i int) int {
	if i < 9 {
		return 0400 >> i
	}
	return 04000 >> (i - 9)
}

func Chmod(q ModeInput) (M, error) {
	n, e := parseMode(strings.TrimSpace(q.Input))
	if q.Bits != nil {
		n = 0
		for i, k := range permissions {
			if q.Bits[k] {
				n |= permissionBit(i)
			}
		}
	} else if e != nil {
		return nil, e
	}
	bits := map[string]bool{}
	s := []byte("---------")
	for i, k := range permissions {
		on := n&permissionBit(i) != 0
		bits[k] = on
		if !on {
			continue
		}
		if i < 9 {
			s[i] = "rwx"[i%3]
		} else {
			j := i - 9
			p := 3*j + 2
			if s[p] == 'x' {
				s[p] = "sst"[j]
			} else {
				s[p] = "SST"[j]
			}
		}
	}
	out := M{"bits": bits, "octal": fmt.Sprintf("%03o", n), "symbolic": string(s), "command": fmt.Sprintf("chmod %03o FILE", n)}
	if q.Umask != "" {
		mask, e := parseMode(q.Umask)
		if e != nil || mask > 0777 || len(q.Umask) > 4 {
			return nil, errors.New("invalid umask")
		}
		out["effective"] = fmt.Sprintf("%03o", n&^mask)
	}
	return out, nil
}
