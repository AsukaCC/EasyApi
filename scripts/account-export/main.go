// Export selected accounts through the pinned source's administrator backup endpoint.
package main

import (
	"archive/zip"
	"bufio"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"time"
)

var uuidText = regexp.MustCompile("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")

type entry struct {
	ID     string `json:"source_account_id"`
	Status string `json:"status"`
	File   string `json:"file,omitempty"`
	SHA256 string `json:"sha256,omitempty"`
}

func fetch(client *http.Client, origin *url.URL, token, id string) ([]byte, string, error) {
	endpoint := *origin
	endpoint.Path = strings.TrimSuffix(endpoint.Path, "/") + "/api/v1/admin/accounts/data"
	endpoint.RawQuery = url.Values{"ids": {id}, "include_proxies": {"true"}}.Encode()
	req, err := http.NewRequest("GET", endpoint.String(), nil)
	if err != nil {
		return nil, "", errors.New("invalid source endpoint")
	}
	req.Header.Set("Authorization", "Bearer "+token)
	resp, err := client.Do(req)
	if err != nil {
		return nil, "", errors.New("source connection failed")
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		return nil, "", fmt.Errorf("source export returned HTTP %d", resp.StatusCode)
	}
	const limit = 8 << 20
	raw, err := io.ReadAll(io.LimitReader(resp.Body, limit+1))
	if err != nil || len(raw) > limit {
		return nil, "", errors.New("cannot read source response within limit")
	}
	var envelope struct {
		Code *int
		Data json.RawMessage
	}
	var pack struct {
		Accounts []map[string]json.RawMessage
		Proxies  []json.RawMessage
		Skipped  int `json:"skipped_shadows"`
	}
	if json.Unmarshal(raw, &envelope) != nil || envelope.Code == nil || *envelope.Code != 0 || json.Unmarshal(envelope.Data, &pack) != nil ||
		pack.Proxies == nil || pack.Accounts == nil {
		return nil, "", errors.New("invalid source backup response")
	}
	switch {
	case len(pack.Accounts) == 1 && pack.Skipped == 0 && pack.Accounts[0] != nil:
		return envelope.Data, "exported", nil
	case len(pack.Accounts) == 0 && len(pack.Proxies) == 0 && pack.Skipped == 1:
		return nil, "shadow", nil
	case len(pack.Accounts) == 0 && len(pack.Proxies) == 0 && pack.Skipped == 0:
		return nil, "unavailable", nil
	default:
		return nil, "", errors.New("ambiguous single-account result")
	}
}

func export(origin, sourceID, token, target string, ids io.Reader) error {
	base, err := url.Parse(origin)
	if err != nil || base.Hostname() == "" || base.User != nil || base.Fragment != "" || base.RawQuery != "" ||
		(base.Scheme != "https" && !(base.Scheme == "http" && (base.Hostname() == "localhost" || net.ParseIP(base.Hostname()).IsLoopback()))) {
		return errors.New("provide an HTTPS source URL or local HTTP endpoint")
	}
	if !uuidText.MatchString(sourceID) || token == "" {
		return errors.New("source UUID and administrator session required")
	}
	client := &http.Client{Timeout: 30 * time.Second, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	file, err := os.CreateTemp(filepath.Dir(target), ".account-export-*")
	if err != nil {
		return err
	}
	defer os.Remove(file.Name())
	defer file.Close()
	z := zip.NewWriter(file)
	manifest := struct {
		Version int     `json:"version"`
		Source  string  `json:"source_id"`
		Entries []entry `json:"entries"`
	}{Version: 1, Source: sourceID}
	seen := make(map[string]bool)
	scanner := bufio.NewScanner(ids)
	for scanner.Scan() {
		id := strings.ToLower(strings.TrimSpace(scanner.Text()))
		if id == "" {
			continue
		}
		if !uuidText.MatchString(id) {
			return errors.New("invalid selected account UUID")
		}
		if seen[id] {
			continue
		}
		seen[id] = true
		data, status, err := fetch(client, base, token, id)
		if err != nil {
			return err
		}
		row := entry{ID: id, Status: status}
		if status == "exported" {
			row.File = "accounts/" + id + ".json"
			row.SHA256 = fmt.Sprintf("%x", sha256.Sum256(data))
			header := &zip.FileHeader{Name: row.File, Method: zip.Deflate}
			header.SetMode(0600)
			out, err := z.CreateHeader(header)
			if err != nil {
				return err
			}
			if _, err = out.Write(data); err != nil {
				return err
			}
		}
		manifest.Entries = append(manifest.Entries, row)
	}
	if err = scanner.Err(); err != nil {
		return err
	}
	if len(seen) == 0 {
		return errors.New("provide at least one account UUID")
	}
	out, err := z.Create("manifest.json")
	if err != nil {
		return err
	}
	if err = json.NewEncoder(out).Encode(manifest); err != nil {
		return err
	}
	if err = z.Close(); err != nil {
		return err
	}
	if err = file.Sync(); err != nil {
		return err
	}
	if err = file.Close(); err != nil {
		return err
	}
	// An incomplete run cannot publish a prefix or replace an earlier backup.
	return os.Link(file.Name(), target)
}

func main() {
	if len(os.Args) != 4 {
		fmt.Fprintln(os.Stderr, "usage: account-export SOURCE_URL SOURCE_UUID NEW_ZIP < selected-uuids.txt")
		os.Exit(2)
	}
	if err := export(os.Args[1], strings.ToLower(os.Args[2]), os.Getenv("EASYAPI_EXPORT_SESSION"), os.Args[3], os.Stdin); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
