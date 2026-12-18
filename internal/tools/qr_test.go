package tools

import (
	"strings"
	"testing"
)

func TestQRStudio(t *testing.T) {
	for q, want := range map[QRRequest]string{
		{Mode: "wifi", SSID: `a;b,c:d"e\f`, Password: "a;b", Hidden: true}:   `WIFI:T:WPA;S:a\;b\,c\:d\"e\\f;P:a\;b;H:true;;`,
		{Mode: "wifi", Security: "nopass", SSID: "Free", Password: "ignore"}: "WIFI:T:nopass;S:Free;;",
		{Mode: "tel", Phone: "+123"}:                                         "tel:+123",
		{Mode: "mailto", Email: "a@b.org", Subject: "hello world"}:           "mailto:a@b.org?subject=hello%20world",
		{Mode: "mecard", Name: "Test", Phone: "012"}:                         "MECARD:N:Test;TEL:012;;",
		{Mode: "text", Input: "<script>"}:                                    "<script>", {Mode: "url", Input: "https://example.org"}: "https://example.org",
	} {
		m, e := QR(q)
		if e != nil || m["payload"] != want || !strings.HasPrefix(m["png"].(string), "data:image/png;base64,iVBOR") || strings.Contains(m["svg"].(string), "<script>") {
			t.Fatal(q, e, m["payload"])
		}
	}
}
