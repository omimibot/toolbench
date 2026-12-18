package server

import (
	"encoding/base64"
	"net/http"
	"net/url"
	"time"

	"github.com/omimibot/toolbench/internal/lanshare"
	"github.com/omimibot/toolbench/internal/qrcode"
)

func registerShare(mux *http.ServeMux, m *lanshare.Manager) {
	mux.HandleFunc("GET /api/share/status", func(w http.ResponseWriter, r *http.Request) {
		st := m.Status()
		var qr string
		if st.Active {
			code, e := qrcode.Encode([]byte(st.URLs[0]))
			if e == nil {
				png, _ := code.PNG(6)
				qr = "data:image/png;base64," + base64.StdEncoding.EncodeToString(png)
			}
		}
		reply(w, 200, struct {
			lanshare.State
			QR string
		}{st, qr})
	})
	for _, action := range []string{"start", "stage", "rotate-pin", "stop"} {
		mux.HandleFunc("POST /api/share/"+action, func(w http.ResponseWriter, r *http.Request) {
			var e error
			switch action {
			case "start":
				var c lanshare.Config
				if !decodeStrict(w, r, 1<<20, &c) {
					return
				}
				e = m.Start(c)
			case "stage":
				var name string
				name, e = url.QueryUnescape(r.Header.Get("X-File-Name"))
				if e == nil {
					// Large local copies can exceed the UI server's normal read timeout.
					http.NewResponseController(w).SetReadDeadline(time.Time{})
					e = m.Stage(name, r.Body)
				}
			case "rotate-pin":
				e = m.Rotate()
			case "stop":
				m.Stop()
			}
			if e != nil {
				fail(w, 400, e.Error())
				return
			}
			reply(w, 200, true)
		})
	}
}
