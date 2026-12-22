package main

import (
	"crypto/pbkdf2"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"crypto/tls"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"
)

type device struct {
	Library string
	Digest  string
	Created time.Time
}
type account struct {
	User, Salt, Verifier, Invite string
	Expires                      time.Time
	Devices                      map[string]device
}
type pairing struct{ User, Password, Invite string }

func randomKey() string {
	b := make([]byte, 32)
	rand.Read(b)
	return base64.RawURLEncoding.EncodeToString(b)
}
func verifier(password, salt string) string {
	h, err := pbkdf2.Key(sha256.New, password, []byte(salt), 600000, 32)
	if err != nil {
		panic(err)
	}
	return base64.RawURLEncoding.EncodeToString(h)
}
func equal(a, b string) bool {
	return subtle.ConstantTimeCompare([]byte(a), []byte(b)) == 1 && len(a) > 0
}

// Synchronize short account transactions with the CLI running via docker compose exec.
func accountFile(dir string, write bool, fn func(*account) error) error {
	f, e := os.OpenFile(filepath.Join(dir, "account.lock"), os.O_CREATE|os.O_RDWR, 0600)
	if e != nil {
		return e
	}
	defer f.Close()
	lock := syscall.LOCK_SH
	if write {
		lock = syscall.LOCK_EX
	}
	if e = syscall.Flock(int(f.Fd()), lock); e != nil {
		return e
	}
	p := filepath.Join(dir, "account.json")
	var a account
	if e = load(p, &a); e != nil {
		return e
	}
	if a.Devices == nil {
		a.Devices = map[string]device{}
	}
	if e = fn(&a); e != nil {
		return e
	}
	if write {
		return saveFile(p, a)
	}
	return nil
}
func configured(a *account) error {
	if a.User == "" || a.Verifier == "" || a.Salt == "" {
		return errors.New("请先初始化账号")
	}
	return nil
}
func setAccount(dir, user, password string) error {
	if len(password) < 14 || len(password) > 512 || strings.TrimSpace(user) == "" || len(user) > 128 {
		return errors.New("用户名不能为空，密码长度 14 至 512 字节")
	}
	salt := randomKey()
	return accountFile(dir, true, func(a *account) error {
		*a = account{User: user, Salt: salt, Verifier: verifier(password, salt)}
		return nil
	})
}
func invite(dir string) (string, error) {
	code := randomKey()[:22]
	e := accountFile(dir, true, func(a *account) error {
		if e := configured(a); e != nil {
			return e
		}
		a.Invite = key(code)
		a.Expires = time.Now().Add(10 * time.Minute)
		return nil
	})
	return code, e
}

var denied = errors.New("账号、密码或一次性配对码无效")

func redeem(dir string, p pairing) (string, error) {
	token := "v5:" + randomKey()
	e := accountFile(dir, true, func(a *account) error {
		if configured(a) != nil || !time.Now().Before(a.Expires) || !equal(a.Invite, key(p.Invite)) || !equal(a.User, p.User) || !equal(a.Verifier, verifier(p.Password, a.Salt)) {
			return denied
		}
		a.Invite = ""
		a.Expires = time.Time{}
		digest := key(token)
		a.Devices[digest[:16]] = device{Digest: digest, Created: time.Now().UTC()}
		return nil
	})
	if e != nil {
		return "", e
	}
	return token, nil
}
func allowed(dir, header string) bool {
	t, ok := strings.CutPrefix(header, "Bearer ")
	if !ok || len(t) != 46 || !strings.HasPrefix(t, "v5:") {
		return false
	}
	h := key(t)
	return accountFile(dir, false, func(a *account) error {
		if !equal(a.Devices[h[:16]].Digest, h) {
			return denied
		}
		return nil
	}) == nil
}
func gateway(s *Storage, dir string) http.Handler {
	var mu sync.Mutex
	var window time.Time
	var attempts int
	files := fileAPI(s)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Method == "POST" && r.URL.Path == "/v1/pair" {
			mu.Lock()
			if time.Since(window) > time.Minute {
				window = time.Now()
				attempts = 0
			}
			attempts++
			blocked := attempts > 10
			mu.Unlock()
			if blocked {
				http.Error(w, "尝试过多，请稍后再试", 429)
				return
			}
			var p pairing
			if json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&p) != nil {
				http.Error(w, "配对请求无效", 400)
				return
			}
			token, e := redeem(dir, p)
			if e != nil {
				http.Error(w, denied.Error(), 401)
				return
			}
			w.Header().Set("Content-Type", "application/json")
			json.NewEncoder(w).Encode(map[string]string{"token": token})
			return
		}
		if !allowed(dir, r.Header.Get("Authorization")) {
			http.Error(w, "设备未配对或授权已撤销", 401)
			return
		}
		files.ServeHTTP(w, r)
	})
}

func publicRemote(address, token, dir string) (*remote, error) {
	u, e := url.Parse(address)
	if e != nil || u.Scheme != "https" || u.Hostname() == "" || u.User != nil || u.RawQuery != "" || u.Fragment != "" || strings.Trim(u.Path, "/") != "" {
		return nil, errors.New("请填写 https://域名:端口，不带路径")
	}
	c := &http.Client{Transport: &http.Transport{TLSClientConfig: &tls.Config{MinVersion: tls.VersionTLS12}, TLSHandshakeTimeout: 10 * time.Second, ResponseHeaderTimeout: 90 * time.Second}, Timeout: 30 * time.Minute, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	return &remote{"https://" + u.Host, token, dir, c}, nil
}
func (r *remote) register(p pairing) (string, error) {
	payload, _ := json.Marshal(p)
	req, e := http.NewRequest("POST", r.base+"/v1/pair", strings.NewReader(string(payload)))
	if e != nil {
		return "", e
	}
	req.Header.Set("Content-Type", "application/json")
	res, e := r.http.Do(req)
	if e != nil {
		return "", e
	}
	defer res.Body.Close()
	if res.StatusCode == 401 {
		return "", denied
	}
	if res.StatusCode != 200 {
		return "", fmt.Errorf("配对失败 HTTP %d", res.StatusCode)
	}
	var v struct{ Token string }
	if json.NewDecoder(io.LimitReader(res.Body, 4096)).Decode(&v) != nil || !strings.HasPrefix(v.Token, "v5:") || len(v.Token) != 46 {
		return "", errors.New("配对响应无效")
	}
	return v.Token, nil
}
