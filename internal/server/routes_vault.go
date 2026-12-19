package server

import (
	"encoding/base64"
	"net/http"
	"strconv"
	"strings"

	"github.com/omimibot/toolbench/internal/auth2fa"
	"github.com/omimibot/toolbench/internal/qrcode"
	"github.com/omimibot/toolbench/internal/vault"
)

type vaultRequest struct {
	Password, NewPassword, ID, URI                           string
	Name, Issuer, Kind, Algorithm, Secret, Encoding, Counter string
	Digits, Period                                           int
	Steam                                                    []int
	Backup                                                   vault.Envelope
	Title, Body                                              string
	Tags                                                     []string
}

func (q vaultRequest) accounts() ([]auth2fa.Account, error) {
	if q.URI != "" {
		list, e := auth2fa.Preview(q.URI)
		if e != nil {
			return nil, e
		}
		for _, i := range q.Steam {
			if i < 0 || i >= len(list) || !list[i].SuggestSteam {
				return nil, auth2fa.ErrInvalid
			}
			list[i].Kind = "steam"
			if e = list[i].Validate(); e != nil {
				return nil, e
			}
		}
		return list, nil
	}
	a := auth2fa.Account{Name: q.Name, Issuer: q.Issuer, Kind: q.Kind, Algorithm: q.Algorithm, Digits: q.Digits, Period: q.Period}
	var e error
	if q.Counter != "" {
		a.Counter, e = strconv.ParseUint(q.Counter, 10, 64)
		if e != nil {
			return nil, auth2fa.ErrInvalid
		}
	}
	a.Secret, e = auth2fa.DecodeSecret(q.Secret, q.Encoding)
	if e != nil {
		return nil, e
	}
	if e = a.Validate(); e != nil {
		return nil, e
	}
	return []auth2fa.Account{a}, nil
}

func registerVault(mux *http.ServeMux, v *vault.Manager) {
	for _, route := range []string{"GET notes", "POST notes", "POST notes/delete", "GET status", "GET codes", "POST init", "POST unlock", "POST lock", "POST password", "POST accounts", "POST accounts/delete", "POST hotp/next", "POST import/preview", "POST import/commit", "POST qr", "POST backup/export", "POST backup/import"} {
		method, path, _ := strings.Cut(route, " ")
		mux.HandleFunc(method+" /api/vault/"+path, func(w http.ResponseWriter, r *http.Request) {
			if r.URL.RawQuery != "" {
				fail(w, 400, "query parameters are not supported")
				return
			}
			var q vaultRequest
			if method == "POST" {
				limit := int64(128 << 10)
				if path == "backup/import" {
					limit = 5 << 20
				}
				if !decodeStrict(w, r, limit, &q) {
					return
				}
			}
			if len(r.Header.Values("X-Vault-Session")) > 1 {
				fail(w, 400, "ambiguous vault session")
				return
			}
			token := r.Header.Get("X-Vault-Session")
			out := map[string]any{}
			var err error
			switch path {
			case "notes", "notes/delete":
				if method == "GET" {
					out["notes"], err = v.Notes(token)
					break
				}
				out["note"], err = v.EditNote(token, vault.Note{ID: q.ID, Title: q.Title, Tags: q.Tags, Body: q.Body}, path == "notes/delete")
			case "status":
				out["state"] = v.State()
			case "init":
				err = v.Init(q.Password)
			case "unlock":
				out["session"], err = v.Unlock(q.Password)
			case "lock":
				err = v.Lock(token)
			case "password":
				err = v.Change(token, q.Password, q.NewPassword)
			case "codes":
				out["server_time"], out["accounts"], err = v.Codes(token)
			case "accounts/delete":
				err = v.Delete(token, q.ID)
			case "hotp/next":
				out["code"], err = v.Next(token, q.ID)
			case "backup/export":
				out["backup"], err = v.Export(token)
			case "backup/import":
				err = v.Restore(token, q.Password, q.Backup)
			case "qr":
				var uri string
				if uri, err = v.URI(token, q.ID); err == nil {
					var c *qrcode.Code
					if c, err = qrcode.Encode([]byte(uri)); err == nil {
						var b []byte
						b, err = c.PNG(6)
						out["image"] = "data:image/png;base64," + base64.StdEncoding.EncodeToString(b)
					}
				}
			case "accounts", "import/preview", "import/commit":
				if err = v.Check(token); err != nil {
					break
				}
				if path != "accounts" && q.URI == "" {
					err = auth2fa.ErrInvalid
					break
				}
				var list []auth2fa.Account
				if list, err = q.accounts(); err != nil {
					break
				}
				if path == "import/preview" {
					for i := range list {
						list[i].Secret = nil
					}
					out["accounts"] = list
				} else {
					err = v.Add(token, list)
				}
			}
			if err != nil {
				status := 400
				if err == vault.ErrSession {
					status = 401
				}
				requestError(w, status, err)
				return
			}
			reply(w, 200, out)
		})
	}
}
