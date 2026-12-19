package server

import (
	"net/http"

	"github.com/omimibot/toolbench/internal/convert"
	"github.com/omimibot/toolbench/internal/tools"
)

func registerPower(mux *http.ServeMux) {
	postToolLimit(mux, "dev/csv-explore", 4<<20, tools.CSVExplore)
	postTool(mux, "dev/json-schema", tools.JSONSchema)
	mux.HandleFunc("POST /api/system/http-client", func(w http.ResponseWriter, r *http.Request) {
		var q tools.HTTPRequest
		if !decodeStrict(w, r, 2<<20, &q) {
			return
		}
		d, e := tools.HTTPClient(r.Context(), q)
		if e != nil {
			fail(w, 400, e.Error())
			return
		}
		reply(w, 200, d)
	})
	postTool(mux, "convert/jsx", tools.JSX)
	postTool(mux, "convert/css", tools.CSS)
	postTool(mux, "dev/math", tools.Math)
	postTool(mux, "dev/units", tools.Units)
	mux.HandleFunc("GET /api/dev/units", func(w http.ResponseWriter, r *http.Request) { reply(w, 200, tools.UnitNames()) })
	postTool(mux, "dev/mock", tools.Mock)
	postTool(mux, "analyze/entities", tools.Entities)
	postTool(mux, "dev/json-types", tools.JSONTypes)
	postToolLimit(mux, "analyze/protobuf", 8<<20, tools.Protobuf)
	postTool(mux, "system/mac", tools.MACAddress)
	postTool(mux, "dev/timezones", tools.Timezones)
	postTool(mux, "security/key-inspect", tools.KeyInspect)
	// Allow two 64 MiB uploads with Base64 overhead.
	postToolLimit(mux, "analyze/hex", 180<<20, tools.HexView)
	postTool(mux, "convert/xml", tools.XML)
	postTool(mux, "dev/env-diff", tools.EnvDiff)
	postTool(mux, "dev/docker-compose", tools.DockerCompose)
	postTool(mux, "security/certgen", tools.CertGen)
	postTool(mux, "ctf/classic", tools.Classic)
	postTool(mux, "convert/qr", tools.QR)
	postTool(mux, "dev/json-query", tools.JSONQuery)
	postTool(mux, "dev/json-diff", tools.JSONDiff)
	postTool(mux, "dev/calc", tools.Calc)
	postTool(mux, "security/keygen", tools.Keygen)
	postTool(mux, "security/hmac", tools.HMAC)
	postTool(mux, "security/http-headers", tools.HTTPHeaders)
	postTool(mux, "security/x509", tools.DecodeX509)
	postTool(mux, "security/regex-test", tools.RegexTest)
	postTool(mux, "system/chmod", tools.Chmod)
	postTool(mux, "system/search", tools.Search)
	postToolLimit(mux, "system/manifest", 16<<20, tools.Manifest)
	postTool(mux, "dev/gitignore", tools.Gitignore)
	postTool(mux, "dev/nginx", tools.Nginx)
	postTool(mux, "dev/template", tools.Template)
	postTool(mux, "analyze/ua", tools.UserAgent)
	postTool(mux, "system/ip-convert", tools.IPConvert)
	postTool(mux, "dev/curl", tools.Curl)
	postTool(mux, "dev/sql", tools.SQL)
	postTool(mux, "dev/markdown", tools.Markdown)
	postTool(mux, "dev/text", tools.TextStudio)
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

func postTool[T any](mux *http.ServeMux, path string, run func(T) (tools.M, error)) {
	postToolLimit(mux, path, 512<<10, run)
}

func postToolLimit[T any](mux *http.ServeMux, path string, limit int64, run func(T) (tools.M, error)) {
	mux.HandleFunc("POST /api/"+path, func(w http.ResponseWriter, r *http.Request) {
		var q T
		if !decodeStrict(w, r, limit, &q) {
			return
		}
		out, err := run(q)
		if err != nil {
			fail(w, 400, err.Error())
			return
		}
		reply(w, 200, out)
	})
}
