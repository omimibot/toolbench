package server

import (
	"bytes"
	"embed"
	"encoding/json"
	"io/fs"
	"net/http"
	"path"
)

//go:embed web
var assets embed.FS

type asset struct {
	url, mime string
	body      []byte
}

var staticAssets = enumerateAssets()

func enumerateAssets() []asset {
	var files []asset
	err := fs.WalkDir(assets, "web", func(name string, entry fs.DirEntry, err error) error {
		if err != nil || entry.IsDir() {
			return err
		}
		var mime string
		switch path.Ext(name) {
		case ".js":
			mime = "text/javascript"
		case ".css":
			mime = "text/css"
		default:
			return nil
		}
		body, err := assets.ReadFile(name)
		if err != nil {
			return err
		}
		files = append(files, asset{name[len("web"):], mime, body})
		return nil
	})
	if err != nil {
		panic(err)
	}
	return files
}

func registerAssets(mux *http.ServeMux, token string) {
	index, err := assets.ReadFile("web/index.html")
	if err != nil {
		panic(err)
	}
	page := bytes.ReplaceAll(index, []byte("__TOKEN__"), []byte(token))
	mux.HandleFunc("GET /{$}", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		if r.Method == http.MethodGet {
			w.Write(page)
		}
	})
	for _, file := range staticAssets {
		mux.HandleFunc("GET "+file.url, func(w http.ResponseWriter, r *http.Request) {
			w.Header().Set("Content-Type", file.mime)
			w.Write(file.body)
		})
	}
}

type Workspace struct {
	ID, Label string
	Tools     []struct{ ID string }
}

// Workspaces reads the same JSON array that drives browser navigation.
func Workspaces() ([]Workspace, error) {
	data, err := assets.ReadFile("web/js/registry.js")
	if err != nil {
		return nil, err
	}
	_, data, _ = bytes.Cut(data, []byte("export const workspaces = "))
	var result []Workspace
	err = json.Unmarshal(bytes.TrimSuffix(bytes.TrimSpace(data), []byte(";")), &result)
	return result, err
}
