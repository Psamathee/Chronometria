package main

import (
	"crypto/ed25519"
	"crypto/rand"
	"crypto/subtle"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math/big"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"time"
)

type Identity struct {
	Cert, Private []byte
	Secret        string
}

func (i Identity) code() string { return base64.RawURLEncoding.EncodeToString(i.Cert) + "." + i.Secret }
func identity(data string) (Identity, error) {
	p := filepath.Join(data, "identity.json")
	var id Identity
	if e := load(p, &id); e != nil {
		return id, e
	}
	if len(id.Private) == ed25519.PrivateKeySize && len(id.Secret) == 43 {
		return id, nil
	}
	if _, e := os.Stat(p); !os.IsNotExist(e) {
		return id, errors.New("配对文件损坏，请恢复备份")
	}
	pub, priv, e := ed25519.GenerateKey(rand.Reader)
	if e != nil {
		return id, e
	}
	token := make([]byte, 32)
	if _, e = rand.Read(token); e != nil {
		return id, e
	}
	id.Secret = base64.RawURLEncoding.EncodeToString(token)
	id.Private = priv
	now := time.Now()
	tpl := &x509.Certificate{SerialNumber: big.NewInt(now.UnixNano()), Subject: pkix.Name{CommonName: "Shilu"}, DNSNames: []string{"shilu.local"}, NotBefore: now.Add(-24 * time.Hour), NotAfter: now.AddDate(10, 0, 0), KeyUsage: x509.KeyUsageDigitalSignature, ExtKeyUsage: []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth}}
	id.Cert, e = x509.CreateCertificate(rand.Reader, tpl, tpl, pub, priv)
	if e != nil {
		return id, e
	}
	return id, saveFile(p, id)
}
func (i Identity) tlsConfig() *tls.Config {
	return &tls.Config{MinVersion: tls.VersionTLS13, Certificates: []tls.Certificate{{Certificate: [][]byte{i.Cert}, PrivateKey: ed25519.PrivateKey(i.Private)}}}
}

type Update struct {
	Path     string
	File     Item
	Previous string
}

func api(s *Storage, secret string) http.Handler {
	files := fileAPI(s)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if secret == "" || subtle.ConstantTimeCompare([]byte(r.Header.Get("Authorization")), []byte("Bearer "+secret)) != 1 {
			http.Error(w, "未配对", 401)
			return
		}
		files.ServeHTTP(w, r)
	})
}
func fileAPI(s *Storage) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		q := r.URL.Query()
		switch r.Method + " " + r.URL.Path {
		case "GET /v1/index":
			files, e := s.scan(q.Get("full") == "1")
			if e != nil {
				http.Error(w, e.Error(), 409)
				return
			}
			w.Header().Set("Content-Type", "application/json")
			json.NewEncoder(w).Encode(files)
		case "GET /v1/file":
			f, e := s.get(q.Get("path"), q.Get("hash"))
			if e != nil {
				http.Error(w, e.Error(), 409)
				return
			}
			defer f.Close()
			w.Header().Set("Content-Type", "application/octet-stream")
			io.Copy(w, f)
		case "PUT /v1/file":
			var v Update
			if json.Unmarshal([]byte(q.Get("update")), &v) != nil {
				http.Error(w, "参数错误", 400)
				return
			}
			if e := s.put(v.Path, v.File, v.Previous, r.Body); e != nil {
				http.Error(w, e.Error(), 409)
				return
			}
			w.WriteHeader(204)
		default:
			http.NotFound(w, r)
		}
	})
}

type Peer interface {
	scan(bool) (Tree, error)
	get(string, string) (*os.File, error)
	put(string, Item, string, io.Reader) error
}
type remote struct {
	base, secret, dir string
	http              *http.Client
}

func connect(address, code, dir string) (*remote, error) {
	if strings.HasPrefix(code, "v5:") {
		return publicRemote(address, code, dir)
	}
	u, e := url.Parse(address)
	if e != nil || u.Scheme != "https" || u.Host == "" || u.User != nil || u.RawQuery != "" || u.Fragment != "" || strings.Trim(u.Path, "/") != "" {
		return nil, errors.New("请填写 https://NAS地址:18767")
	}
	cert, secret, _ := strings.Cut(strings.TrimSpace(code), ".")
	der, e := base64.RawURLEncoding.DecodeString(cert)
	if e != nil || len(secret) != 43 {
		return nil, errors.New("请粘贴完整的配对码")
	}
	leaf, e := x509.ParseCertificate(der)
	if e != nil {
		return nil, errors.New("配对码中的证书无效")
	}
	pool := x509.NewCertPool()
	pool.AddCert(leaf)
	c := &http.Client{Transport: &http.Transport{TLSClientConfig: &tls.Config{MinVersion: tls.VersionTLS13, ServerName: "shilu.local", RootCAs: pool}, TLSHandshakeTimeout: 10 * time.Second}, Timeout: 30 * time.Minute, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	return &remote{"https://" + u.Host, secret, dir, c}, nil
}
func (r *remote) call(verb, k string, body io.Reader) (io.ReadCloser, error) {
	req, e := http.NewRequest(verb, r.base+"/v1/"+k, body)
	if e != nil {
		return nil, e
	}
	req.Header.Set("Authorization", "Bearer "+r.secret)
	res, e := r.http.Do(req)
	if e != nil {
		var x *url.Error
		if errors.As(e, &x) {
			return nil, fmt.Errorf("连接 NAS 失败 %w", x.Err)
		}
		return nil, e
	}
	if res.StatusCode >= 300 {
		defer res.Body.Close()
		b, _ := io.ReadAll(io.LimitReader(res.Body, 512))
		return nil, errors.New(strings.TrimSpace(string(b)))
	}
	return res.Body, nil
}
func (r *remote) scan(full bool) (Tree, error) {
	v := "index"
	if full {
		v += "?full=1"
	}
	b, e := r.call("GET", v, nil)
	if e != nil {
		return nil, e
	}
	defer b.Close()
	var t Tree
	e = json.NewDecoder(b).Decode(&t)
	for p, x := range t {
		if !valid(p) || x.Size < 0 {
			return nil, errors.New("服务器返回了无效目录")
		}
		x.Raw = ""
		t[p] = x
	}
	return t, e
}
func (r *remote) put(p string, v Item, prev string, b io.Reader) error {
	v.Raw = ""
	msg, _ := json.Marshal(Update{p, v, prev})
	res, e := r.call("PUT", "file?update="+url.QueryEscape(string(msg)), b)
	if e == nil {
		res.Close()
	}
	return e
}
func (r *remote) get(p, h string) (*os.File, error) {
	res, e := r.call("GET", "file?path="+url.QueryEscape(p)+"&hash="+h, nil)
	if e != nil {
		return nil, e
	}
	defer res.Close()
	f, e := os.CreateTemp(r.dir, ".receive-")
	if e != nil {
		return nil, e
	}
	os.Remove(f.Name())
	n, e := io.Copy(f, io.LimitReader(res, maxSize+1))
	if e == nil && n <= maxSize {
		_, e = f.Seek(0, 0)
		if e == nil {
			return f, nil
		}
	}
	f.Close()
	return nil, errors.New("下载未完成，目标未写入")
}
