package main

import (
	"crypto/x509"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestGateway(t *testing.T) {
	data, root := t.TempDir(), t.TempDir()
	s, e := openStore(root, data)
	if e != nil {
		t.Fatal(e)
	}
	defer s.root.Close()
	pass := "long-test-only-secret"
	if e = setAccount(data, "test", pass); e != nil {
		t.Fatal(e)
	}
	srv := httptest.NewTLSServer(gateway(s, data))
	defer srv.Close()
	c, e := publicRemote(srv.URL, "", data)
	if e != nil {
		t.Fatal(e)
	}
	if _, e = c.scan(false); e == nil {
		t.Fatal("untrusted certificate")
	}
	trust := x509.NewCertPool()
	trust.AddCert(srv.Certificate())
	c.http.Transport.(*http.Transport).TLSClientConfig.RootCAs = trust
	if _, e = c.scan(false); e == nil {
		t.Fatal("anonymous")
	}
	code, _ := invite(data)
	p := pairing{"test", "wrong", code}
	if _, e = c.register(p); e == nil {
		t.Fatal("wrong password")
	}
	p.Password = pass
	c.secret, e = c.register(p)
	if e != nil {
		t.Fatal(e)
	}
	if _, e = c.register(p); e == nil {
		t.Fatal("reuse")
	}
	if _, e = c.scan(false); e != nil {
		t.Fatal(e)
	}
	value := "archive"
	if e = c.put("新文稿.txt", Item{Hash: key(value), Size: int64(len(value))}, "", strings.NewReader(value)); e != nil {
		t.Fatal(e)
	}
	if _, e = c.scan(false); e != nil {
		t.Fatal(e)
	}
	file, e := c.get("新文稿.txt", key(value))
	if e != nil {
		t.Fatal(e)
	}
	file.Close()
	b, _ := os.ReadFile(filepath.Join(root, "新文稿.txt"))
	if string(b) != value {
		t.Fatal("upload")
	}
	p.Invite, _ = invite(data)
	accountFile(data, true, func(a *account) error { a.Devices = nil; a.Expires = time.Now().Add(-time.Minute); return nil })
	if _, e = c.scan(false); e == nil {
		t.Fatal("revoked")
	}
	if _, e = c.register(p); e == nil {
		t.Fatal("expired")
	}
}
