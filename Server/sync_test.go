package main

import (
	"bytes"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func ok(t *testing.T, e error) {
	t.Helper()
	if e != nil {
		t.Fatal(e)
	}
}
func write(t *testing.T, p, s string) {
	t.Helper()
	ok(t, os.MkdirAll(filepath.Dir(p), 0700))
	ok(t, os.WriteFile(p, []byte(s), 0600))
}
func read(t *testing.T, p string) string {
	t.Helper()
	b, e := os.ReadFile(p)
	ok(t, e)
	return string(b)
}
func pick(t *testing.T, r Result, p, state string) Action {
	t.Helper()
	for _, x := range r.Rows {
		if x.Path == p {
			if x.State != state {
				t.Fatal(x.State, state)
			}
			return x.Action
		}
	}
	t.Fatal(p)
	return Action{}
}
func TestWorkflow(t *testing.T) {
	home := t.TempDir()
	local := t.TempDir()
	nas := t.TempDir()
	p := "20260101_示例/通知.docx"
	l := filepath.Join(local, p)
	n := filepath.Join(nas, p)
	write(t, l, "local")
	write(t, filepath.Join(local, "~$通知.docx"), "private")
	write(t, filepath.Join(nas, "仅NAS.txt"), "remote")
	ok(t, os.Symlink(n, filepath.Join(local, "link")))
	q := Request{Local: local, NAS: nas, Command: "scan"}
	run := func() Result { r, e := q.run(home); ok(t, e); return r }
	a := run()
	if len(a.Rows) != 3 {
		t.Fatal(len(a.Rows))
	}
	if _, e := os.Stat(n); !os.IsNotExist(e) {
		t.Fatal("scan wrote to NAS")
	}
	q.Command = "apply"
	q.Direction = "up"
	q.Actions = []Action{pick(t, a, p, "local")}
	r := run()
	pick(t, r, p, "same")
	if read(t, n) != "local" {
		t.Fatal("upload")
	}
	write(t, l, "new local")
	q.Command = "scan"
	r = run()
	q.Actions = []Action{pick(t, r, p, "up")}
	write(t, n, "server change")
	q.Command = "apply"
	if _, e := q.run(home); e == nil || read(t, n) != "server change" {
		t.Fatal("stale plan")
	}
	q.Command = "scan"
	r = run()
	act := pick(t, r, p, "both")
	q.Command = "apply"
	q.Direction = "down"
	q.Actions = []Action{act}
	r = run()
	if read(t, l) != "server change" {
		t.Fatal("download")
	}
	copies, _ := filepath.Glob(filepath.Join(r.Backup, "*", p))
	if len(copies) != 1 || read(t, copies[0]) != "new local" {
		t.Fatal("backup")
	}
	ok(t, os.Remove(l))
	q.Command = "scan"
	r = run()
	pick(t, r, p, "remote")
	if read(t, n) != "server change" {
		t.Fatal("unexpected delete")
	}
}
func TestPartialWrite(t *testing.T) {
	s, e := openStore(t.TempDir(), t.TempDir())
	ok(t, e)
	defer s.root.Close()
	for _, p := range []string{"../leak", "/outside", ".hidden", "folder/../foo", "~/../../foo"} {
		if s.put(p, Item{Hash: key(""), Size: 0}, "", bytes.NewReader(nil)) == nil {
			t.Fatal(p)
		}
	}
	if s.put("bad.txt", Item{Hash: key("1234"), Size: 4}, "", strings.NewReader("12")) == nil {
		t.Fatal("partial accepted")
	}
	if _, e = s.root.Stat("bad.txt"); !os.IsNotExist(e) {
		t.Fatal("partial visible")
	}
}
func TestDirectories(t *testing.T) {
	a, b, c := t.TempDir(), t.TempDir(), t.TempDir()
	ok(t, os.Mkdir(filepath.Join(b, "工作"), 0700))
	write(t, filepath.Join(b, "工作", "b.txt"), "test")
	q := Request{Local: a, NAS: b, Folder: "工作", Command: "scan"}
	r, e := q.run(c)
	ok(t, e)
	pick(t, r, "b.txt", "remote")
	q.NAS = a
	if _, e = q.run(c); e == nil {
		t.Fatal("overlap")
	}
}

func TestHTTPS(t *testing.T) {
	a, b, c := t.TempDir(), t.TempDir(), t.TempDir()
	data := t.TempDir()
	ident, e := identity(data)
	ok(t, e)
	store, e := openStore(b, data)
	ok(t, e)
	defer store.root.Close()
	srv := httptest.NewUnstartedServer(api(store, ident.Secret))
	srv.TLS = ident.tlsConfig()
	srv.StartTLS()
	defer srv.Close()
	file := "调研材料/说明.txt"
	write(t, filepath.Join(a, file), "初版")
	w := Request{Command: "scan", Local: a, NAS: srv.URL, Code: ident.code()}
	r, e := w.run(c)
	ok(t, e)
	if r.Offline != "" {
		t.Fatal(r.Offline)
	}
	w.Command = "apply"
	w.Direction = "up"
	w.Actions = []Action{pick(t, r, file, "local")}
	_, e = w.run(c)
	ok(t, e)
	if read(t, filepath.Join(b, file)) != "初版" {
		t.Fatal("first upload")
	}
	write(t, filepath.Join(a, file), "更新版本")
	w.Command = "scan"
	r, e = w.run(c)
	ok(t, e)
	w.Command = "apply"
	w.Actions = []Action{pick(t, r, file, "up")}
	_, e = w.run(c)
	ok(t, e)
	if read(t, filepath.Join(b, file)) != "更新版本" {
		t.Fatal("update")
	}
	write(t, filepath.Join(b, file), "远端第二轮更新")
	w.Command = "scan"
	r, e = w.run(c)
	ok(t, e)
	w.Command = "apply"
	w.Direction = "down"
	w.Actions = []Action{pick(t, r, file, "down")}
	_, e = w.run(c)
	ok(t, e)
	if read(t, filepath.Join(a, file)) != "远端第二轮更新" {
		t.Fatal("download")
	}
}
