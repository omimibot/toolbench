package server

import (
	"encoding/base64"
	"encoding/json"
	"image"
	"image/gif"
	"io"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/omimibot/toolbench/internal/convert"
)

func TestStudio(t *testing.T) {
	h := New(host)
	token := session(t, h)
	b, _ := convert.Encode(image.NewNRGBA(image.Rect(0, 0, 3, 4)), "png", 90)
	for path, v := range map[string]any{"convert/image": map[string]any{"image": b, "format": "bmp", "rotate": 90}, "convert/pdf": map[string]any{"images": [][]byte{b, b}}, "pin/capabilities": nil, "pin/native": map[string]string{"path": "/tmp/evil"}} {
		method := "POST"
		if v == nil {
			method = "GET"
		}
		body, _ := json.Marshal(v)
		if request(h, method, "/api/"+path, host, "", "", string(body)).Code != 403 {
			t.Fatal(path)
		}
		w := request(h, method, "/api/"+path, host, "", token, string(body))
		if path == "pin/native" {
			if w.Code != 400 {
				t.Fatal(path)
			}
			continue
		}
		if w.Code != 200 {
			t.Fatal(path, w.Body.String())
		}
		if path == "convert/image" && !strings.Contains(w.Body.String(), `"width":4`) {
			t.Fatal(w.Body.String())
		}
		if path == "convert/pdf" && (!strings.HasPrefix(w.Body.String(), "%PDF-1.4") || w.Header().Get("Content-Disposition") == "") {
			t.Fatal(path)
		}
	}
}

func TestStudioSlots(t *testing.T) {
	h := New(host)
	key := session(t, h)
	entered, release := make(chan struct{}), make(chan struct{})
	r := httptest.NewRequest("POST", "http://"+host+"/api/convert/image", nil)
	r.Header.Set("X-Toolbench-Token", key)
	r.Body = io.NopCloser(blockingReader{entered, release})
	done := make(chan struct{})
	go func() { defer close(done); h.ServeHTTP(httptest.NewRecorder(), r) }()
	<-entered
	for _, path := range []string{"pdf", "gif", "text-pdf"} {
		if busy := request(h, "POST", "/api/convert/"+path, host, "", key, "{}"); busy.Code != 429 {
			t.Error(path, busy.Code)
		}
	}
	small := request(h, "POST", "/api/dev/json", host, "", key, `{"input":"{}","mode":"format"}`)
	close(release)
	<-done
	if small.Code != 200 {
		t.Fatal(small.Code)
	}
}

type blockingReader struct{ entered, release chan struct{} }

func (b blockingReader) Read([]byte) (int, error) { close(b.entered); <-b.release; return 0, io.EOF }

func TestPDFInspectionSources(t *testing.T) {
	h := New(host)
	token := session(t, h)
	b := []byte("%PDF-1.7\n/Type/Page\ntrailer << /Info << /Title (Report) >> >>")
	path := filepath.Join(t.TempDir(), "report.pdf")
	if err := os.WriteFile(path, b, 0600); err != nil {
		t.Fatal(err)
	}
	for _, q := range []map[string]any{{"path": path}, {"data": b}} {
		body, _ := json.Marshal(q)
		w := request(h, "POST", "/api/convert/pdf-inspect", host, "", token, string(body))
		if w.Code != 200 || !strings.Contains(w.Body.String(), `"Title":"Report"`) {
			t.Fatal(w.Code, w.Body.String())
		}
	}
	if err := os.Truncate(path, (32<<20)+1); err != nil {
		t.Fatal(err)
	}
	body, _ := json.Marshal(map[string]string{"path": path})
	if w := request(h, "POST", "/api/convert/pdf-inspect", host, "", token, string(body)); w.Code != 400 {
		t.Fatal(w.Code)
	}
}

func TestAnimationResponse(t *testing.T) {
	h := New(host)
	key := session(t, h)
	b, _ := convert.Encode(image.NewNRGBA(image.Rect(0, 0, 2, 3)), "png", 90)
	body, _ := json.Marshal(map[string]any{"frames": [][]byte{b, b}})
	resp := request(h, "POST", "/api/convert/gif", host, "", key, string(body))
	var result struct {
		URL    string `json:"data_url"`
		Base64 string
	}
	if err := json.Unmarshal(resp.Body.Bytes(), &result); err != nil || result.URL != "data:image/gif;base64,"+result.Base64 {
		t.Fatal(err, resp.Body.String())
	}
	g, err := gif.DecodeAll(base64.NewDecoder(base64.StdEncoding, strings.NewReader(result.Base64)))
	if err != nil || g.LoopCount != 0 || len(g.Delay) != 2 || g.Delay[0] != 25 {
		t.Fatal(err, g)
	}
}
