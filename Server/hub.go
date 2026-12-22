package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

const card = "Chronometria.txt"

type library struct {
	id, digest string
	api        http.Handler
}
type hub struct {
	dir, setup string
	books      map[string]library
	mu         sync.Mutex
	minute     int64
	attempts   int
}

func writeNew(p, text string) error {
	f, e := os.OpenFile(p, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if e != nil {
		return e
	}
	_, e = f.WriteString(text)
	closeErr := f.Close()
	if e != nil {
		return e
	}
	return closeErr
}
func newHub(parent, data, selection string) (*hub, error) {
	h := &hub{dir: data, books: map[string]library{}}
	names := strings.Split(selection, ",")
	for _, raw := range names {
		name := strings.TrimSpace(raw)
		if !valid(name) || strings.Contains(name, "/") || name == "*" {
			return nil, errors.New("LIBRARIES 请填写已有的一级目录名，以英文逗号分隔")
		}
		folder := filepath.Join(parent, name)
		st, e := os.Lstat(folder)
		if e != nil || !st.IsDir() {
			return nil, fmt.Errorf("项目库 %s 不存在或是链接", name)
		}
	}
	for _, raw := range names {
		name := strings.TrimSpace(raw)
		folder := filepath.Join(parent, name)
		p := filepath.Join(folder, card)
		dir := filepath.Join(data, "libraries", key(name))
		if err := os.MkdirAll(dir, 0700); err != nil {
			return nil, err
		}
		binding := filepath.Join(dir, "identity.json")
		var identity struct{ ID, Digest string }
		if e := load(binding, &identity); e != nil {
			return nil, e
		}
		st, e := os.Lstat(p)
		if os.IsNotExist(e) {
			id, code := randomKey()[:20], randomKey()
			body := "Chronometria / " + name + "\nLibrary ID: " + id + "\nPairing code: " + code + "\n请仅复制第三行冒号后的配对码。不要分享或上传此文件。\n"
			if err := writeNew(p, body); err != nil {
				return nil, err
			}
			identity.ID = id
			identity.Digest = key(code)
			if err := saveFile(binding, identity); err != nil {
				return nil, err
			}
		} else {
			if e != nil || !st.Mode().IsRegular() || st.Size() > 2048 {
				return nil, fmt.Errorf("%s 的身份文件无效", name)
			}
			b, e := os.ReadFile(p)
			lines := strings.Split(string(b), "\n")
			if e != nil || len(lines) < 3 || identity.ID == "" || lines[0] != "Chronometria / "+name || lines[1] != "Library ID: "+identity.ID || !strings.HasPrefix(lines[2], "Pairing code: ") || !equal(identity.Digest, key(strings.TrimPrefix(lines[2], "Pairing code: "))) {
				return nil, fmt.Errorf("%s 的身份文件与 data 不匹配，已停止，未覆盖原文件", name)
			}
		}
		if _, ok := h.books[identity.ID]; ok {
			return nil, errors.New("库身份重复")
		}
		store, e := openStore(folder, dir)
		if e != nil {
			return nil, e
		}
		h.books[identity.ID] = library{identity.ID, identity.Digest, fileAPI(store)}
	}
	setup := filepath.Join(data, "Setup.txt")
	e := accountFile(data, false, func(a *account) error {
		if a.User != "" {
			return configured(a)
		}
		if _, e := os.Lstat(filepath.Join(data, "account.json")); !os.IsNotExist(e) {
			return errors.New("账号配置异常")
		}
		if _, e := os.Lstat(setup); os.IsNotExist(e) {
			if err := writeNew(setup, randomKey()+"\n"); err != nil {
				return err
			}
		}
		b, e := os.ReadFile(setup)
		if e != nil {
			return e
		}
		code := strings.TrimSpace(string(b))
		if len(code) != 43 {
			return errors.New("初始化码无效")
		}
		h.setup = key(code)
		return nil
	})
	return h, e
}
func (h *hub) limit() bool {
	h.mu.Lock()
	defer h.mu.Unlock()
	n := time.Now().Unix() / 60
	if h.minute != n {
		h.minute = n
		h.attempts = 0
	}
	h.attempts++
	return h.attempts > 15
}
func (h *hub) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.Header().Set("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'")
	if r.Method == "POST" && (r.URL.Path == "/" || r.URL.Path == "/v1/pair") && h.limit() {
		http.Error(w, "请稍后重试", 429)
		return
	}
	if r.URL.Path == "/" {
		h.page(w, r)
		return
	}
	if r.Method == "POST" && r.URL.Path == "/v1/pair" {
		var p pairing
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&p) != nil {
			http.Error(w, "参数无效", 400)
			return
		}
		token := "v5:" + randomKey()
		e := accountFile(h.dir, true, func(a *account) error {
			if configured(a) != nil {
				return denied
			}
			for _, book := range h.books {
				if equal(book.digest, key(p.Invite)) && equal(a.User, p.User) && equal(a.Verifier, verifier(p.Password, a.Salt)) {
					d := key(token)
					a.Devices[d[:16]] = device{Library: book.id, Digest: d, Created: time.Now().UTC()}
					return nil
				}
			}
			return denied
		})
		if e != nil {
			http.Error(w, "账号、密码或项目库配对码无效", 401)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		json.NewEncoder(w).Encode(map[string]string{"token": token})
		return
	}
	token, ok := strings.CutPrefix(r.Header.Get("Authorization"), "Bearer v5:")
	if !ok || len(token) != 43 {
		http.Error(w, "未配对", 401)
		return
	}
	d := key("v5:" + token)
	var book library
	e := accountFile(h.dir, false, func(a *account) error {
		dev := a.Devices[d[:16]]
		if !equal(dev.Digest, d) {
			return denied
		}
		book = h.books[dev.Library]
		if book.api == nil {
			return denied
		}
		return nil
	})
	if e != nil {
		http.Error(w, "设备或项目库未授权", 401)
		return
	}
	book.api.ServeHTTP(w, r)
}
func (h *hub) page(w http.ResponseWriter, r *http.Request) {
	if r.Method != "GET" && r.Method != "POST" {
		http.Error(w, "", 405)
		return
	}
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	active := false
	if e := accountFile(h.dir, false, func(a *account) error { active = a.User != ""; return nil }); e != nil {
		http.Error(w, "读取账号失败", 500)
		return
	}
	if r.Method == "POST" {
		r.Body = http.MaxBytesReader(w, r.Body, 4096)
		u, p := strings.TrimSpace(r.PostFormValue("user")), r.PostFormValue("password")
		e := accountFile(h.dir, true, func(a *account) error {
			if a.User != "" || len(h.setup) == 0 || !equal(h.setup, key(strings.TrimSpace(r.PostFormValue("setup")))) {
				return denied
			}
			if u == "" || len(u) > 128 || len(p) < 14 || len(p) > 512 || p != r.PostFormValue("repeat") {
				return denied
			}
			a.User = u
			a.Salt = randomKey()
			a.Verifier = verifier(p, a.Salt)
			return nil
		})
		if e != nil {
			http.Error(w, "注册已关闭或输入有误，请返回检查初始化码、用户名及两次密码。", 403)
			return
		}
		os.Remove(filepath.Join(h.dir, "Setup.txt"))
		http.Redirect(w, r, "/", 303)
		return
	}
	fmt.Fprint(w, pageTop)
	if active {
		fmt.Fprint(w, "<h1>时录已就绪</h1><p>管理员已注册，注册入口已关闭。请在时录客户端输入管理员账号、密码和目标库的配对码。</p>")
		return
	}
	fmt.Fprint(w, pageForm)
}

const pageTop = `<!doctype html><html lang="zh"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>时录 · Chronometria</title><style>*{box-sizing:border-box}body{margin:0;padding:7vh 16px;background:#eef2ed;color:#183c36;font:15px/1.65 system-ui}main{max-width:455px;margin:auto;padding:32px;background:white;border-radius:20px;box-shadow:0 12px 48px #203e3410}b{letter-spacing:3px;color:#33715e}h1{margin:20px 0 0;font-size:26px}p{color:#52665d}input,button{width:100%;font:inherit;border:1px solid #d7dfda;border-radius:8px;padding:10px;margin:4px 0 14px}button{background:#175e4c;color:white;margin:10px 0 0;cursor:pointer}</style><main><b>时录 · CHRONOMETRIA</b>`
const pageForm = `<h1>创建首位管理员</h1><p>在 NAS 的 data 文件夹中打开 Setup.txt，复制其中的初始化码。注册后该入口自动关闭。</p><form method="post" action="/"><label>初始化码<input type="password" name="setup" autocomplete="off" required></label><label>管理员账号<input name="user" autocomplete="username" required></label><label>密码 · 至少 14 个字符<input type="password" name="password" minlength="14" autocomplete="new-password" required></label><label>确认密码<input type="password" name="repeat" autocomplete="new-password" required></label><button>注册并启用时录</button></form></main></html>`
