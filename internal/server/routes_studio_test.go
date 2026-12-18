package server

import (
	"encoding/json"
	"image"
	"io"
	"net/http/httptest"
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
	busy := request(h, "POST", "/api/convert/pdf", host, "", key, "{}")
	small := request(h, "POST", "/api/dev/json", host, "", key, `{"input":"{}","mode":"format"}`)
	close(release)
	<-done
	if busy.Code != 429 || small.Code != 200 {
		t.Fatal(busy.Code, small.Code)
	}
}

type blockingReader struct{ entered, release chan struct{} }

func (b blockingReader) Read([]byte) (int, error) { close(b.entered); <-b.release; return 0, io.EOF }
