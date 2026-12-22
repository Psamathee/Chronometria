package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestMulti(t *testing.T) {
	root, dir := t.TempDir(), t.TempDir()
	for _, name := range []string{"Uranometria", "冬夏", "other"} {
		os.Mkdir(filepath.Join(root, name), 0700)
		os.WriteFile(filepath.Join(root, name, name+".doc"), []byte(name), 0600)
	}
	h, err := newHub(root, dir, "Uranometria,冬夏")
	if err != nil {
		t.Fatal(err)
	}
	if _, e := os.Stat(filepath.Join(root, "other", card)); !os.IsNotExist(e) {
		t.Fatal("unlisted")
	}
	read := func(p string) string {
		b, e := os.ReadFile(p)
		if e != nil {
			t.Fatal(e)
		}
		return strings.TrimSpace(string(b))
	}
	post := func(code string) int {
		vals := url.Values{"user": {"tester"}, "password": {"test-only-long-password"}, "repeat": {"test-only-long-password"}, "setup": {code}}
		req := httptest.NewRequest("POST", "/", strings.NewReader(vals.Encode()))
		req.Header.Set("Content-Type", "application/x-www-form-urlencoded")
		w := httptest.NewRecorder()
		h.ServeHTTP(w, req)
		return w.Code
	}
	code := read(filepath.Join(dir, "Setup.txt"))
	if post("bad") != 403 || post(code) != 303 || post(code) != 403 {
		t.Fatal("first admin")
	}
	if _, e := os.Stat(filepath.Join(dir, "Setup.txt")); !os.IsNotExist(e) {
		t.Fatal("setup file")
	}
	h, err = newHub(root, dir, "Uranometria,冬夏")
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"Uranometria", "冬夏"} {
		txt := read(filepath.Join(root, name, card))
		invite := strings.TrimPrefix(strings.Split(txt, "\n")[2], "Pairing code: ")
		b, _ := json.Marshal(pairing{"tester", "test-only-long-password", invite})
		w := httptest.NewRecorder()
		h.ServeHTTP(w, httptest.NewRequest("POST", "/v1/pair", strings.NewReader(string(b))))
		var result map[string]string
		json.Unmarshal(w.Body.Bytes(), &result)
		if len(result["token"]) != 46 {
			t.Fatal("pair")
		}
		call := func(method, path string) *httptest.ResponseRecorder {
			req := httptest.NewRequest(method, path, nil)
			req.Header.Set("Authorization", "Bearer "+result["token"])
			w := httptest.NewRecorder()
			h.ServeHTTP(w, req)
			return w
		}
		w = call(http.MethodGet, "/v1/index")
		var tree Tree
		if json.Unmarshal(w.Body.Bytes(), &tree) != nil || len(tree) != 1 || tree[name+".doc"].Hash != key(name) {
			t.Fatal("isolation", w.Body.String())
		}
		if call("GET", "/v1/file?path=Chronometria.txt&hash="+key(txt+"\n")).Code == 200 {
			t.Fatal("card visible")
		}
		if call("GET", "/v1/file?path=../other/other.doc&hash="+key("other")).Code == 200 {
			t.Fatal("escape")
		}
	}
}
