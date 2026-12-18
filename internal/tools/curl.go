package tools

import (
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"go/format"
	"net/http"
	"net/url"
	"sort"
	"strings"
)

// Tokenize only. Never expand variables, run commands or open files.
func shellWords(s string) ([]string, error) {
	var words []string
	var b strings.Builder
	quote := byte(0)
	started := false
	for i := 0; i < len(s); i++ {
		c := s[i]
		if c == '\\' && quote != '\'' {
			i++
			if i == len(s) {
				return nil, errors.New("unfinished escape")
			}
			c = s[i]
			if c == '\n' {
				continue
			}
			if quote == '"' && !strings.ContainsRune("\\$`\"", rune(c)) {
				b.WriteByte('\\')
			}
		} else if quote != 0 {
			if quote == c {
				quote = 0
				continue
			}
		} else if c == '\'' || c == '"' {
			quote = c
			started = true
			continue
		} else if strings.ContainsRune(" \r\n\t", rune(c)) {
			if started {
				words = append(words, b.String())
				b.Reset()
				started = false
			}
			continue
		}
		started = true
		b.WriteByte(c)
	}
	if quote != 0 {
		return nil, errors.New("unterminated quote")
	}
	if started {
		words = append(words, b.String())
	}
	return words, nil
}

func literal(s string) string { b, _ := json.Marshal(s); return string(b) }

func psLiteral(s string) string {
	return "'" + strings.NewReplacer("'", "''", "‘", "‘‘", "’", "’’", "‚", "‚‚", "‛", "‛‛").Replace(s) + "'"
}

func pythonBool(v bool) string {
	if v {
		return "True"
	}
	return "False"
}

func Curl(q Source) (M, error) {
	words, e := shellWords(strings.TrimSpace(q.Input))
	if e != nil {
		return nil, e
	}
	if len(words) < 2 || words[0] != "curl" {
		return nil, errors.New("expected curl and a URL")
	}
	method, target := "", ""
	headers := map[string]string{}
	var parts []string
	follow, insecure := false, false
	for i := 1; i < len(words); i++ {
		arg := words[i]
		if !strings.HasPrefix(arg, "-") {
			if target != "" {
				return nil, errors.New("only one URL supported")
			}
			target = arg
			continue
		}
		if arg == "--location" || arg == "-L" || arg == "-Lk" || arg == "-kL" {
			follow = true
			insecure = insecure || arg == "-Lk" || arg == "-kL"
			continue
		}
		if arg == "--insecure" || arg == "-k" {
			insecure = true
			continue
		}
		key, val, attached := strings.Cut(arg, "=")
		if !strings.HasPrefix(arg, "--") && len(arg) > 2 {
			key, val, attached = arg[:2], arg[2:], true
		}
		if !attached {
			i++
			if i == len(words) {
				return nil, errors.New("missing option value")
			}
			val = words[i]
		}
		switch key {
		case "-X", "--request":
			method = val
		case "-H", "--header":
			k, v, ok := strings.Cut(val, ":")
			if !ok || k == "" {
				return nil, errors.New("expected header name: value")
			}
			headers[http.CanonicalHeaderKey(k)] = strings.TrimSpace(v)
		case "-u", "--user":
			headers["Authorization"] = "Basic " + base64.StdEncoding.EncodeToString([]byte(val))
		case "-b", "--cookie":
			headers["Cookie"] = val
		case "-A", "--user-agent":
			headers["User-Agent"] = val
		case "-d", "--data", "--data-raw", "--data-binary", "--data-urlencode":
			if key != "--data-raw" && strings.HasPrefix(val, "@") {
				return nil, errors.New("file uploads are unsupported")
			}
			if key == "--data-urlencode" {
				name, value, ok := strings.Cut(val, "=")
				if !ok {
					value = val
					name = ""
				}
				val = strings.ReplaceAll(url.QueryEscape(value), "+", "%20")
				if name != "" {
					val = name + "=" + val
				}
			}
			parts = append(parts, val)
		default:
			return nil, fmt.Errorf("unsupported option %s", key)
		}
	}
	u, e := url.Parse(target)
	if e != nil || u.Host == "" || (u.Scheme != "http" && u.Scheme != "https") {
		return nil, errors.New("expected HTTP or HTTPS URL")
	}
	body := strings.Join(parts, "&")
	if method == "" {
		method = "GET"
		if len(parts) > 0 {
			method = "POST"
		}
	}
	if _, e := http.NewRequest(method, target, nil); e != nil {
		return nil, e
	}
	goBody, pyBody, jsBody, psBody := "nil", "", "", ""
	imports := "\"net/http\";\"io\";\"os\""
	if len(parts) > 0 {
		if _, ok := headers["Content-Type"]; !ok {
			headers["Content-Type"] = "application/x-www-form-urlencoded"
		}
		imports += ";\"strings\""
		goBody = "strings.NewReader(" + literal(body) + ")"
		pyBody = ", data=" + literal(body) + ".encode('utf-8')"
		jsBody = ",\n  body: " + literal(body)
		psBody = " -Body " + psLiteral(body)
	}
	client := "client := &http.Client{}\n"
	redirect := "follow"
	if !follow {
		client += "client.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }\n"
		redirect = "manual"
		psBody += " -MaximumRedirection 0"
	}
	if insecure {
		imports += ";\"crypto/tls\""
		client += "client.Transport = &http.Transport{TLSClientConfig:&tls.Config{InsecureSkipVerify:true}}\n"
		psBody += " -SkipCertificateCheck"
	}
	keys := []string{}
	for k := range headers {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	var gh, ph strings.Builder
	for _, k := range keys {
		v := headers[k]
		if k == "Host" {
			fmt.Fprintf(&gh, "req.Host = %s\n", literal(v))
		} else {
			fmt.Fprintf(&gh, "req.Header.Set(%s,%s)\n", literal(k), literal(v))
		}
		fmt.Fprintf(&ph, "  %s = %s\n", psLiteral(k), psLiteral(v))
	}
	src, err := format.Source([]byte(fmt.Sprintf(`package main
import (%s)
func main(){
req,err:=http.NewRequest(%s,%s,%s)
if err!=nil{panic(err)}
%s%s
res,err:=client.Do(req)
if err!=nil{panic(err)}
defer res.Body.Close()
io.Copy(os.Stdout,res.Body)
}`, imports, literal(method), literal(target), goBody, gh.String(), client)))
	if err != nil {
		return nil, err
	}
	h, _ := json.MarshalIndent(headers, "", "  ")
	py := fmt.Sprintf("import requests\n\nresponse = requests.request(%s, %s, headers=%s%s, allow_redirects=%s, verify=%s)\nprint(response.text)", literal(method), literal(target), h, pyBody, pythonBool(follow), pythonBool(!insecure))
	js := fmt.Sprintf("fetch(%s, {\n  method: %s,\n  headers: %s,\n  redirect: %s%s\n}).then(r => r.text()).then(console.log).catch(console.error);", literal(target), literal(method), h, literal(redirect), jsBody)
	if insecure {
		js = "// Fetch cannot disable TLS certificate verification.\n" + js
	}
	ps := fmt.Sprintf("$headers = @{\n%s}\nInvoke-RestMethod -Uri %s -Method %s -Headers $headers%s", ph.String(), psLiteral(target), psLiteral(method), psBody)
	return M{"go": string(src), "python": py, "javascript": js, "powershell": ps}, nil
}
