package tools

import (
	"crypto/rand"
	"encoding/hex"
	"errors"
	"fmt"
	"math"
	"math/big"
	"net/netip"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"
)

func cronField(s string, lo, hi int, names string) ([]bool, error) {
	bad := fmt.Errorf("invalid cron field %q (range %d–%d)", s, lo, hi)
	out := make([]bool, hi+1)
	number := func(t string) int {
		for i, n := range strings.Fields(names) {
			if strings.EqualFold(t, n) {
				return lo + i
			}
		}
		x, e := strconv.ParseUint(t, 10, 16)
		if e != nil {
			return -1
		}
		return int(x)
	}
	for _, part := range strings.Split(s, ",") {
		base, stepText, has := strings.Cut(part, "/")
		step := 1
		if has {
			n, e := strconv.ParseUint(stepText, 10, 16)
			if e != nil || n == 0 {
				return nil, bad
			}
			step = int(n)
		}
		a, b := lo, hi
		if base != "*" {
			left, right, ranged := strings.Cut(base, "-")
			a = number(left)
			if ranged {
				b = number(right)
			} else if !has {
				b = a
			}
		}
		if a < lo || b > hi || a > b {
			return nil, bad
		}
		for i := a; i <= b; i += step {
			out[i] = true
		}
	}
	return out, nil
}
func Cron(r Request) (M, error) { return schedule(r.Input, time.Now()) }
func schedule(expr string, now time.Time) (M, error) {
	expr = strings.TrimSpace(expr)
	if s := map[string]string{"@hourly": "0 * * * *", "@daily": "0 0 * * *", "@weekly": "0 0 * * 0", "@monthly": "0 0 1 * *"}[expr]; s != "" {
		expr = s
	}
	p := strings.Fields(expr)
	if len(p) != 5 || len(expr) > 512 {
		return nil, errors.New("expected five cron fields or @hourly, @daily, @weekly, @monthly")
	}
	var f [5][]bool
	var desc []string
	for i, label := range []string{"minute", "hour", "day of month", "month", "weekday"} {
		v, e := cronField(p[i], []int{0, 0, 1, 1, 0}[i], []int{59, 23, 31, 12, 7}[i], []string{"", "", "", "jan feb mar apr may jun jul aug sep oct nov dec", "sun mon tue wed thu fri sat"}[i])
		if e != nil {
			return nil, e
		}
		f[i] = v
		s := strings.NewReplacer("*/", "every ", "-", " through ", "/", " step ", ",", ", ").Replace(p[i])
		switch {
		case s == "*":
			s = "every " + label
		case strings.HasPrefix(s, "every ") && !strings.Contains(s, ","):
			s += " " + label + "s"
		default:
			s = label + " " + s
		}
		desc = append(desc, s)
	}
	or := !strings.HasPrefix(p[2], "*") && !strings.HasPrefix(p[4], "*")
	if or {
		desc[4] += " (or day of month)"
	}
	summary := "UTC · " + strings.Join(desc, " · ")
	if minute, e := strconv.Atoi(p[0]); e == nil {
		if hour, e := strconv.Atoi(p[1]); e == nil {
			summary = fmt.Sprintf("At %02d:%02d UTC · %s", hour, minute, strings.Join(desc[2:], " · "))
		} else if expr == "0 * * * *" {
			summary = "At the start of every hour (UTC)"
		}
	}
	var runs []M
	// Walk calendar days in UTC so nonexistent dates and leap days are bounded.
	for day := now.UTC().Truncate(24 * time.Hour); day.Year() <= now.Year()+50; day = day.AddDate(0, 0, 1) {
		d, w := f[2][day.Day()], f[4][day.Weekday()] || day.Weekday() == 0 && f[4][7]
		if !f[3][day.Month()] || !(d && w || or && (d || w)) {
			continue
		}
		for h, on := range f[1] {
			if !on {
				continue
			}
			for m, on := range f[0] {
				if !on {
					continue
				}
				t := day.Add(time.Duration(h*60+m) * time.Minute)
				if t.After(now) {
					runs = append(runs, M{"utc": t.Format(time.RFC3339), "local": t.Local().Format(time.RFC3339)})
					if len(runs) == 10 {
						return M{"summary": summary, "runs": runs}, nil
					}
				}
			}
		}
	}
	return nil, errors.New("no matching calendar date")
}
func CIDR(r Request) (M, error) {
	p, e := netip.ParsePrefix(strings.TrimSpace(r.Input))
	if e != nil {
		return nil, e
	}
	a := p.Addr()
	network := p.Masked().Addr()
	mask := a.AsSlice()
	wild := a.AsSlice()
	last := network.AsSlice()
	for i := range mask {
		mask[i] = byte(255 << max(0, 8*(i+1)-p.Bits()))
		wild[i] = ^mask[i]
		last[i] |= wild[i]
	}
	addr := func(b []byte) netip.Addr { x, _ := netip.AddrFromSlice(b); return x }
	bits := a.BitLen() - p.Bits()
	first, end := network, addr(last)
	scope := "public"
	switch {
	case a.IsPrivate():
		scope = "private"
	case a.IsLoopback():
		scope = "loopback"
	case netip.MustParsePrefix("100.64.0.0/10").Contains(a):
		scope = "CGNAT"
	case a.IsLinkLocalUnicast():
		scope = "link-local"
	case a.IsMulticast():
		scope = "multicast"
	case !a.IsGlobalUnicast():
		scope = "special"
	}
	out := M{"network": network, "netmask": addr(mask), "wildcard": addr(wild), "scope": scope, "total": new(big.Int).Lsh(big.NewInt(1), uint(bits)).String(), "class": "IPv6"}
	if a.Is4() {
		out["broadcast"] = end
		if bits > 1 {
			first = first.Next()
			end = end.Prev()
		}
		n := a.As4()[0]
		switch {
		case n < 128:
			out["class"] = "A"
		case n < 192:
			out["class"] = "B"
		case n < 224:
			out["class"] = "C"
		case n < 240:
			out["class"] = "D"
		default:
			out["class"] = "E"
		}
	}
	out["first"], out["last"] = first, end
	if r.Other != "" {
		ip, e := netip.ParseAddr(strings.TrimSpace(r.Other))
		if e != nil {
			return nil, e
		}
		out["contains"] = p.Contains(ip)
	}
	return out, nil
}

type rgb [3]float64

var functional = regexp.MustCompile(`^(rgb|hsl)\(\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?%?)\s*,\s*(\d+(?:\.\d+)?%?)\s*\)$`)

func parseColor(s string, bg rgb) (rgb, error) {
	s = strings.ToLower(strings.TrimSpace(s))
	bad := errors.New("expected #rgb, #rrggbb, #rrggbbaa, rgb(0–255, …) or hsl(0–360, 0–100%, 0–100%)")
	var c rgb
	if strings.HasPrefix(s, "#") {
		s = s[1:]
		if len(s) == 3 {
			s = s[:1] + s[:1] + s[1:2] + s[1:2] + s[2:] + s[2:]
		}
		b, e := hex.DecodeString(s)
		if e != nil || len(b) != 3 && len(b) != 4 {
			return c, bad
		}
		alpha := 1.
		if len(b) == 4 {
			alpha = float64(b[3]) / 255
		}
		for i := range c {
			c[i] = alpha*float64(b[i]) + (1-alpha)*bg[i]
		}
		return c, nil
	}
	m := functional.FindStringSubmatch(s)
	if m == nil {
		return c, bad
	}
	for i := range c {
		v := m[i+2]
		if strings.HasSuffix(v, "%") != (i > 0 && m[1] == "hsl") {
			return c, bad
		}
		c[i], _ = strconv.ParseFloat(strings.TrimSuffix(v, "%"), 64)
	}
	if m[1] == "rgb" {
		if max(c[0], c[1], c[2]) > 255 {
			return c, bad
		}
		return c, nil
	}
	h, sat, l := c[0], c[1]/100, c[2]/100
	if h > 360 || sat > 1 || l > 1 {
		return c, bad
	}
	for i, n := range []float64{0, 8, 4} {
		k := math.Mod(n+h/30, 12)
		c[i] = 255 * (l - sat*min(l, 1-l)*max(-1, min(k-3, 9-k, 1)))
	}
	return c, nil
}
func (c rgb) hex() string {
	return fmt.Sprintf("#%02X%02X%02X", int(math.Round(c[0])), int(math.Round(c[1])), int(math.Round(c[2])))
}
func (c rgb) lum() float64 {
	var y float64
	for i, x := range c {
		x /= 255
		if x <= .04045 {
			x /= 12.92
		} else {
			x = math.Pow((x+.055)/1.055, 2.4)
		}
		y += x * []float64{.2126, .7152, .0722}[i]
	}
	return y
}
func Color(r Request) (M, error) {
	if r.Other == "" {
		r.Other = "#fff"
	}
	bg, e := parseColor(r.Other, rgb{255, 255, 255})
	if e != nil {
		return nil, e
	}
	c, e := parseColor(r.Input, bg)
	if e != nil {
		return nil, e
	}
	x, y, z := c[0]/255, c[1]/255, c[2]/255
	v, a := max(x, y, z), min(x, y, z)
	d, l := v-a, (v+a)/2
	var h, s, t float64
	if d > 0 {
		switch v {
		case x:
			h = (y - z) / d
		case y:
			h = 2 + (z-x)/d
		default:
			h = 4 + (x-y)/d
		}
		h = math.Mod(h*60+360, 360)
		s = d / (1 - math.Abs(2*l-1))
		t = d / v
	}
	u, w := c.lum(), bg.lum()
	ratio := (max(u, w) + .05) / (min(u, w) + .05)
	var palette []string
	for i := -4; i <= 4; i++ {
		tone := c
		for j, b := range tone {
			tone[j] = b*(1-math.Abs(float64(i))/5) + 51*float64(max(0, i))
		}
		palette = append(palette, tone.hex())
	}
	return M{"hex": c.hex(), "background": bg.hex(), "rgb": fmt.Sprintf("rgb(%.0f, %.0f, %.0f)", c[0], c[1], c[2]), "hsl": fmt.Sprintf("hsl(%.1f, %.1f%%, %.1f%%)", h, s*100, l*100), "hsv": fmt.Sprintf("hsv(%.1f, %.1f%%, %.1f%%)", h, t*100, v*100), "luminance": u, "ratio": ratio, "AA normal": ratio >= 4.5, "AA large": ratio >= 3, "AAA normal": ratio >= 7, "AAA large": ratio >= 4.5, "palette": palette}, nil
}

var words = strings.Fields("acorn amber apple apron arch arrow atlas autumn bamboo basket bay beach bear bell birch bloom blue boat bolt bread brook cabin cactus camel candle cedar cherry cloud clover coast coral crane dawn deer delta dune eagle earth echo elm ember fern field finch flame flower forest fox frost garden glass gold grape green grove harbor hazel hill honey horse island jade jasmine kite lake lantern leaf lemon lily lion lotus maple meadow mint moon moss mountain night north oak ocean olive orange owl pearl pebble pine plum pond quartz rain raven reef river robin rose ruby sail sand seed shell silver sky snow solar sparrow spring star stone storm sun swift tiger trail tree valley violet water wave willow wind wing wolf wood yellow zebra")

const nano = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"

var sequence struct {
	sync.Mutex
	ms      int64
	counter int
}

func randomID(mode string) (string, error) {
	var b [16]byte
	if _, e := rand.Read(b[:]); e != nil {
		return "", e
	}
	if mode != "uuidv4" {
		ms := time.Now().UnixMilli()
		if mode == "uuidv7" {
			sequence.Lock()
			defer sequence.Unlock()
			if ms > sequence.ms {
				sequence.ms = ms
				sequence.counter = 0
			} else {
				sequence.counter++
				if sequence.counter == 4096 {
					sequence.ms++
					sequence.counter = 0
				}
			}
			ms = sequence.ms
			b[6] = 0x70 | byte(sequence.counter>>8)
			b[7] = byte(sequence.counter)
		}
		for i := 5; i >= 0; i-- {
			b[i] = byte(ms)
			ms >>= 8
		}
		if mode == "ulid" {
			n := new(big.Int).SetBytes(b[:])
			var id [26]byte
			for i := 25; i >= 0; i-- {
				id[i] = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"[n.Uint64()&31]
				n.Rsh(n, 5)
			}
			return string(id[:]), nil
		}
	} else {
		b[6] = b[6]&15 | 64
	}
	b[8] = b[8]&63 | 128
	return fmt.Sprintf("%x-%x-%x-%x-%x", b[:4], b[4:6], b[6:8], b[8:10], b[10:]), nil
}
func Secrets(r Request) (M, error) {
	count, n := r.Count, r.Length
	if count == 0 {
		count = 1
	}
	if count < 1 || count > 500 || n < 0 || n > 256 {
		return nil, errors.New("count 1–500, length 1–256")
	}
	var alphabet []string
	var bits float64
	join := ""
	switch r.Mode {
	case "password", "nanoid":
		chars := nano
		if r.Mode == "password" {
			chars += "!@#$%^&*+="
		}
		alphabet = strings.Split(chars, "")
		if n == 0 {
			n = 21
		}
	case "passphrase":
		alphabet = words
		join = "-"
		if n == 0 {
			n = 10
		}
	case "uuidv4":
		bits = 122
	case "uuidv7":
		bits = 62
	case "ulid":
		bits = 80
	default:
		return nil, errors.New("unknown generator")
	}
	var values []string
	for i := 0; i < count; i++ {
		if alphabet == nil {
			id, e := randomID(r.Mode)
			if e != nil {
				return nil, e
			}
			values = append(values, id)
			continue
		}
		bits = float64(n) * math.Log2(float64(len(alphabet)))
		parts := make([]string, n)
		for j := range parts {
			x, e := rand.Int(rand.Reader, big.NewInt(int64(len(alphabet))))
			if e != nil {
				return nil, e
			}
			parts[j] = alphabet[x.Int64()]
		}
		values = append(values, strings.Join(parts, join))
	}
	return M{"values": values, "entropy_bits": bits}, nil
}
