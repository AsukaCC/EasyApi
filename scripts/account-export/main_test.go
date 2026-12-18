package main

import (
	"archive/zip"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestSingleIDExports(t *testing.T) {
	const first = "00000000-0000-4000-8000-000000000001"
	const second = "00000000-0000-4000-8000-000000000002"
	const shadow = "00000000-0000-4000-8000-000000000003"
	const missing = "00000000-0000-4000-8000-000000000004"
	const denied = "00000000-0000-4000-8000-000000000005"
	packs := map[string]string{
		first:   `{"accounts":[{"name":"Twin","extra":{"amount":9999999999.0000000001}}],"proxies":[]}`,
		second:  `{"accounts":[{"name":"Twin","extra":{"amount":9999999999.0000000002}}],"proxies":[]}`,
		shadow:  `{"accounts":[],"proxies":[],"skipped_shadows":1}`,
		missing: `{"accounts":[],"proxies":[]}`,
	}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		ids := r.URL.Query()["ids"]
		if r.URL.Path != "/api/v1/admin/accounts/data" || len(ids) != 1 || r.Header.Get("Authorization") != "Bearer test-session" || r.URL.Query().Get("include_proxies") != "true" {
			http.Error(w, "invalid request", 400)
			return
		}
		data, ok := packs[ids[0]]
		if !ok {
			http.Error(w, "step-up required", 403)
			return
		}
		fmt.Fprintf(w, `{"code":0,"data":%s}`, data)
	}))
	defer server.Close()
	dir := t.TempDir()
	target := filepath.Join(dir, "export.zip")
	run := func(file string, ids ...string) error {
		return export(server.URL, first, "test-session", file, strings.NewReader(strings.Join(ids, "\n")))
	}
	if err := run(target, second, shadow, second, missing, first); err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(target)
	if err != nil || info.Mode().Perm() != 0600 {
		t.Fatal("unexpected archive permissions")
	}
	z, err := zip.OpenReader(target)
	if err != nil {
		t.Fatal(err)
	}
	defer z.Close()
	read := func(name string) []byte {
		t.Helper()
		f, err := z.Open(name)
		if err != nil {
			t.Fatal(err)
		}
		defer f.Close()
		raw, err := io.ReadAll(f)
		if err != nil {
			t.Fatal(err)
		}
		return raw
	}
	var m struct {
		Version int
		Source  string `json:"source_id"`
		Entries []entry
	}
	if err := json.Unmarshal(read("manifest.json"), &m); err != nil {
		t.Fatal(err)
	}
	if len(z.File) != 3 || m.Source != first || m.Version != 1 || len(m.Entries) != 4 {
		t.Fatal("unexpected inventory")
	}
	for i, id := range []string{second, shadow, missing, first} {
		e := m.Entries[i]
		if e.ID != id {
			t.Fatal("unexpected account order")
		}
		if id == shadow || id == missing {
			if e.File != "" || e.SHA256 != "" || (id == shadow && e.Status != "shadow") || (id == missing && e.Status != "unavailable") {
				t.Fatal("invalid skipped account")
			}
			continue
		}
		b := read(e.File)
		if e.Status != "exported" || string(b) != packs[id] || e.SHA256 != fmt.Sprintf("%x", sha256.Sum256(b)) {
			t.Fatal("backup does not match selected account")
		}
	}
	if err := run(target, first); err == nil {
		t.Fatal("replaced existing export")
	}
	partial := filepath.Join(dir, "partial.zip")
	if err := run(partial, first, denied); err == nil {
		t.Fatal("published incomplete export")
	}
	files, err := os.ReadDir(dir)
	if err != nil || len(files) != 1 || files[0].Name() != "export.zip" {
		t.Fatal("left partial backup")
	}
}
