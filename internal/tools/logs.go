package tools

import (
	"bufio"
	"compress/gzip"
	"encoding/json"
	"io"
	"net"
	"net/url"
	"regexp"
	"sort"
	"strings"
)

var levelRE = regexp.MustCompile(`(?i)\b(trace|debug|info|warn(?:ing)?|err(?:or)?|fatal|panic|critical)\b`)
var statusRE = regexp.MustCompile(`(?i)(?:status(?:_code)?["':= ]+|HTTP/[0-9.]+[" ]+)([1-5]\d\d)\b`)
var number = regexp.MustCompile(`(?i)\b(?:[a-f\d-]{8,}|\d+)\b`)
var stamp = regexp.MustCompile(`\d{4}-\d\d-\d\d[T ]\d\d:\d\d`)
var ipRE = regexp.MustCompile(`\b(?:\d{1,3}\.){3}\d{1,3}\b`)
var indicators = map[string]*regexp.Regexp{
	"SQLi":    regexp.MustCompile(`(?i)union\s+(?:all\s+)?select|or\s+['"]?1['"]?=['"]?1|sleep\(`),
	"LFI":     regexp.MustCompile(`\.\.[/\\]|/etc/passwd`),
	"CMDi":    regexp.MustCompile(`(?i)(?:;|&&|\||\$\()\s*(?:id|whoami|cat|curl|wget|bash|sh)\b`),
	"XSS":     regexp.MustCompile(`(?i)<script|javascript:|on(?:error|load)=`),
	"scanner": regexp.MustCompile(`(?i)sqlmap|nikto|nmap|gobuster|dirbuster|nuclei|masscan`)}

type count struct {
	Name  string
	Count int
}

func rank(m map[string]int) []count {
	a := []count{}
	for k, n := range m {
		a = append(a, count{k, n})
	}
	sort.Slice(a, func(i, j int) bool { return a[i].Count > a[j].Count })
	return a[:min(20, len(a))]
}

func Logs(r Request) (M, error)      { return logs(r, false) }
func Forensics(r Request) (M, error) { return logs(r, true) }

type bucket struct {
	Time          string
	Lines, Errors int
	Rate          float64
}

func logs(r Request, ctf bool) (M, error) {
	f, e := open(r)
	if e != nil {
		return nil, e
	}
	defer f.Close()
	br := bufio.NewReader(f)
	var reader io.Reader = br
	if b, _ := br.Peek(2); string(b) == "\x1f\x8b" {
		z, e := gzip.NewReader(br)
		if e != nil {
			return nil, e
		}
		defer z.Close()
		reader = z
	}
	levels, status, templates, ips, iocs := map[string]int{}, map[string]int{}, map[string]int{}, map[string]int{}, map[string]int{}
	flags := []string{}
	timeline := []bucket{}
	n := 0
	sc := bufio.NewScanner(reader)
	sc.Buffer(nil, 2<<20)
	for sc.Scan() {
		line := sc.Text()
		n++
		if ctf {
			decoded, _ := url.QueryUnescape(line)
			hits := 0
			for k, re := range indicators {
				if re.MatchString(line) || decoded != line && re.MatchString(decoded) {
					iocs[k]++
					hits++
				}
			}
			if len(flags) < 200 {
				a := hunt(line)
				for _, flag := range a[:min(len(a), 200-len(flags))] {
					flags = append(flags, strings.Clone(flag))
				}
				hits += len(a)
			}
			if hits > 0 {
				if ip := ipRE.FindString(line); net.ParseIP(ip) != nil && (len(ips) < 50000 || ips[ip] > 0) {
					ips[strings.Clone(ip)] += hits
				}
			}
			continue
		}
		msg := line
		level := levelRE.FindString(line)
		if strings.HasPrefix(line, "{") {
			var obj map[string]any
			if json.Unmarshal(sc.Bytes(), &obj) == nil {
				for _, k := range []string{"msg", "message"} {
					if v, ok := obj[k].(string); ok {
						msg = v
						break
					}
				}
				if v, ok := obj["level"].(string); ok {
					level = levelRE.FindString(v)
				}
			}
		}
		level = strings.ToLower(level)
		switch level {
		case "":
			level = "other"
		case "warning":
			level = "warn"
		case "err":
			level = "error"
		}
		levels[level]++
		bad := level == "error" || level == "fatal" || level == "panic" || level == "critical"
		if m := statusRE.FindStringSubmatch(line); m != nil {
			status[strings.Clone(m[1])]++
			bad = bad || m[1][0] == '5'
		}
		t := stamp.FindString(line)
		if len(timeline) == 0 || len(timeline) < 2000 && (timeline[len(timeline)-1].Time != t || t == "" && timeline[len(timeline)-1].Lines >= 100) {
			timeline = append(timeline, bucket{Time: strings.Clone(t)})
		}
		b := &timeline[len(timeline)-1]
		b.Lines++
		if bad {
			b.Errors++
			key := number.ReplaceAllString(stamp.ReplaceAllString(msg[:min(512, len(msg))], "<time>"), "#")
			if len(templates) < 10000 || templates[key] > 0 {
				templates[key]++
			}
		}
		b.Rate = float64(b.Errors) / float64(b.Lines)
	}
	if e = sc.Err(); e != nil {
		return nil, e
	}
	if ctf {
		return M{"lines": n, "flags": flags, "indicators": iocs, "suspicious_ips": rank(ips)}, nil
	}
	return M{"lines": n, "levels": levels, "status": status, "timeline": timeline, "templates": rank(templates)}, nil
}
