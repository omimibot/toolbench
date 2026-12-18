package server

import (
	"net/http"

	"github.com/omimibot/toolbench/internal/convert"
	"github.com/omimibot/toolbench/internal/tools"
)

func registerPower(mux *http.ServeMux) {
	mux.HandleFunc("POST /api/convert/data", func(w http.ResponseWriter, r *http.Request) {
		var q struct{ From, To, Input string }
		if !decodeStrict(w, r, 6<<20, &q) {
			return
		}
		s, e := convert.Data(q.From, q.To, q.Input)
		if e != nil {
			fail(w, 400, e.Error())
			return
		}
		reply(w, 200, tools.M{"output": s})
	})
	renamer := new(tools.Renamer)
	for _, action := range []string{"preview", "apply", "undo", "history"} {
		method := "POST"
		if action == "history" {
			method = "GET"
		}
		mux.HandleFunc(method+" /api/disk/rename/"+action, func(w http.ResponseWriter, r *http.Request) {
			var q tools.RenameRequest
			if method == "POST" && !decodeStrict(w, r, 16384, &q) {
				return
			}
			result, e := renamer.Run(action, q)
			if e != nil {
				fail(w, 400, e.Error())
				return
			}
			reply(w, 200, result)
		})
	}
}
