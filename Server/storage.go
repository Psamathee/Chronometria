package main

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"strings"
	"sync"
	"time"
	"unicode/utf8"

	"shilu/internal/text/unicode/norm"
)

const maxSize int64 = 32 << 30

type Item struct {
	Hash string `json:"hash"`
	Size int64  `json:"size"`
	Time int64  `json:"time"`
	Dir  bool   `json:"dir"`
	Raw  string `json:"raw,omitempty"`
}
type Tree map[string]Item
type Storage struct {
	root  *os.Root
	data  string
	mu    sync.Mutex
	cache Tree
}

func openStore(folder, data string) (*Storage, error) {
	if folder == "" || data == "" {
		return nil, errors.New("未选择目录")
	}
	r, e := os.OpenRoot(folder)
	if e != nil {
		return nil, e
	}
	s := &Storage{root: r, data: data}
	return s, nil
}
func valid(s string) bool {
	if !fs.ValidPath(s) || s == "." || !utf8.ValidString(s) || strings.ContainsAny(s, "\\:\n\r\x00") {
		return false
	}
	for _, n := range strings.Split(s, "/") {
		if strings.EqualFold(n, "Chronometria.txt") || strings.HasPrefix(n, ".") || strings.HasPrefix(n, "~$") || strings.HasSuffix(n, ".") {
			return false
		}
		switch strings.ToLower(n) {
		case "@eadir", "#recycle", "@recycle", "__macosx", "desktop.ini", "thumbs.db", "$recycle.bin", "system volume information", "@snapshot", "@recyclebin":
			return false
		}
	}
	return true
}
func digest(r io.Reader) (string, error) {
	h := sha256.New()
	_, e := io.Copy(h, r)
	return hex.EncodeToString(h.Sum(nil)), e
}
func key(s string) string { v := sha256.Sum256([]byte(s)); return hex.EncodeToString(v[:]) }
func saveFile(p string, x any) error {
	if e := os.MkdirAll(filepath.Dir(p), 0700); e != nil {
		return e
	}
	f, e := os.CreateTemp(filepath.Dir(p), ".save-")
	if e != nil {
		return e
	}
	defer os.Remove(f.Name())
	e = json.NewEncoder(f).Encode(x)
	if e == nil {
		e = f.Sync()
	}
	if err := f.Close(); e == nil {
		e = err
	}
	if e != nil {
		return e
	}
	return os.Rename(f.Name(), p)
}
func load(p string, x any) error {
	b, e := os.ReadFile(p)
	if os.IsNotExist(e) {
		return nil
	}
	if e != nil {
		return e
	}
	return json.Unmarshal(b, x)
}
func (s *Storage) check(raw string) (fs.FileInfo, error) {
	if !valid(raw) {
		return nil, errors.New("路径不可用")
	}
	for parent := path.Dir(raw); parent != "."; parent = path.Dir(parent) {
		st, e := s.root.Lstat(parent)
		if e != nil {
			return nil, e
		}
		if !st.IsDir() {
			return nil, errors.New("目录路径已改变")
		}
	}
	st, e := s.root.Lstat(raw)
	if e != nil {
		return nil, e
	}
	if !st.Mode().IsRegular() && !st.IsDir() {
		return nil, errors.New("不处理链接或特殊文件")
	}
	return st, nil
}
func (s *Storage) inspect(raw string, old Item) (Item, error) {
	st, e := s.check(raw)
	if e != nil {
		return Item{}, e
	}
	if st.IsDir() {
		return Item{Dir: true, Hash: "folder", Raw: raw}, nil
	}
	v := Item{Size: st.Size(), Time: st.ModTime().UnixNano(), Raw: raw}
	if old.Hash != "" && !old.Dir && v.Size == old.Size && v.Time == old.Time && raw == old.Raw {
		return old, nil
	}
	f, e := s.root.Open(raw)
	if e != nil {
		return Item{}, e
	}
	defer f.Close()
	v.Hash, e = digest(f)
	if e != nil {
		return Item{}, e
	}
	end, err := f.Stat()
	if err != nil || !os.SameFile(st, end) || end.Size() != v.Size || end.ModTime().UnixNano() != v.Time {
		return Item{}, errors.New("正在修改文件，请保存后重试")
	}
	return v, nil
}
func (s *Storage) scan(full bool) (Tree, error)             { return s.walk(full, "") }
func (s *Storage) scanProject(project string) (Tree, error) { return s.walk(false, project) }
func (s *Storage) walk(full bool, project string) (Tree, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	old := s.cache
	if old == nil && !full {
		_ = load(filepath.Join(s.data, "index.json"), &old)
	}
	if full {
		old = nil
	}
	out := Tree{}
	seen := map[string]bool{}
	err := fs.WalkDir(s.root.FS(), ".", func(raw string, d fs.DirEntry, e error) error {
		if e != nil {
			return e
		}
		if raw == "." {
			return nil
		}
		if project != "" && norm.NFC.String(strings.SplitN(raw, "/", 2)[0]) != project {
			if d.IsDir() {
				return fs.SkipDir
			}
			return nil
		}
		if !valid(raw) || d.Type()&fs.ModeSymlink != 0 {
			if d.IsDir() {
				return fs.SkipDir
			}
			return nil
		}
		if !d.IsDir() && !d.Type().IsRegular() {
			return nil
		}
		name := norm.NFC.String(raw)
		k := strings.ToLower(name)
		if seen[k] {
			return fmt.Errorf("路径仅大小写或 Unicode 不同，请手工区分 %s", name)
		}
		seen[k] = true
		v, err := s.inspect(raw, old[name])
		if err != nil {
			return err
		}
		out[name] = v
		return nil
	})
	if err != nil {
		return nil, err
	}
	if project != "" {
		return out, nil
	}
	if err = saveFile(filepath.Join(s.data, "index.json"), out); err != nil {
		return nil, err
	}
	s.cache = out
	return out, nil
}
func (s *Storage) get(p, expected string) (*os.File, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if !valid(p) {
		return nil, errors.New("无效路径")
	}
	raw := s.cache[p].Raw
	if raw == "" {
		raw = p
	}
	v, e := s.inspect(raw, Item{})
	if e != nil {
		return nil, e
	}
	if v.Dir || v.Hash != expected {
		return nil, errors.New("源文件已变化，请重新比较")
	}
	return s.root.Open(raw)
}
func (s *Storage) dest(p string) (string, error) {
	if !valid(p) || norm.NFC.String(p) != p {
		return "", errors.New("无效路径")
	}
	raw := ""
	components := strings.Split(p, "/")
	for i, name := range components {
		next := path.Join(raw, name)
		normal := strings.Join(components[:i+1], "/")
		if x := s.cache[normal].Raw; x != "" {
			next = x
		}
		if i < len(components)-1 {
			if e := s.root.Mkdir(next, 0750); e != nil && !os.IsExist(e) {
				return "", e
			}
			st, e := s.root.Lstat(next)
			if e != nil || !st.IsDir() {
				return "", errors.New("不能通过链接或普通文件创建目录")
			}
		}
		raw = next
	}
	return raw, nil
}

// Stage on the target filesystem. Recheck both the bytes and predecessor
// before committing. Never delete a path missing from the source.
func (s *Storage) put(p string, v Item, prev string, body io.Reader) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	if v.Size < 0 || v.Size > maxSize {
		return errors.New("超过 32 GiB 单文件上限")
	}
	raw, e := s.dest(p)
	if e != nil {
		return e
	}
	if v.Dir {
		if prev != "" || v.Hash != "folder" {
			return errors.New("目录目标冲突")
		}
		if e = s.root.Mkdir(raw, 0750); os.IsExist(e) {
			st, err := s.root.Lstat(raw)
			if err == nil && st.IsDir() {
				return nil
			}
		}
		return e
	}
	if len(v.Hash) != 64 {
		return errors.New("校验值无效")
	}
	tmp := path.Join(path.Dir(raw), ".shilu-"+key(fmt.Sprint(time.Now().UnixNano(), p))[:24])
	f, e := s.root.OpenFile(tmp, os.O_CREATE|os.O_WRONLY|os.O_EXCL, 0600)
	if e != nil {
		return e
	}
	defer s.root.Remove(tmp)
	h := sha256.New()
	n, e := io.Copy(io.MultiWriter(f, h), io.LimitReader(body, v.Size+1))
	if e == nil {
		e = f.Sync()
	}
	err := f.Close()
	if e != nil {
		return e
	}
	if err != nil {
		return err
	}
	if n != v.Size || hex.EncodeToString(h.Sum(nil)) != v.Hash {
		return errors.New("源内容变化或传输不完整，已取消")
	}
	if v.Time > 0 {
		mt := time.Unix(0, v.Time)
		if e = s.root.Chtimes(tmp, mt, mt); e != nil {
			return e
		}
	}
	if prev == "" {
		// No-replace creation. An existing target must never be overwritten.
		if e = createExclusive(s.root, tmp, raw); e != nil {
			return fmt.Errorf("无法安全新建，已有同名文件或卷不支持独占创建 %w", e)
		}
		return nil
	}
	old, e := s.inspect(raw, Item{})
	if e != nil || old.Dir || old.Hash != prev {
		return errors.New("目标已变动，未覆盖，请重新比较")
	}
	st, e := s.root.Lstat(raw)
	if e != nil {
		return e
	}
	if e = s.root.Chmod(tmp, st.Mode().Perm()); e != nil {
		return e
	}
	backup := filepath.Join(s.data, "Versions", time.Now().UTC().Format("20060102T150405.000000000Z"), filepath.FromSlash(p))
	if e = os.MkdirAll(filepath.Dir(backup), 0700); e != nil {
		return e
	}
	src, e := s.root.Open(raw)
	if e != nil {
		return e
	}
	b, e := os.OpenFile(backup, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0600)
	if e != nil {
		src.Close()
		return e
	}
	got, e := digest(io.TeeReader(src, b))
	src.Close()
	if e == nil {
		e = b.Sync()
	}
	err = b.Close()
	if e != nil || err != nil || got != prev {
		return errors.New("旧版本备份失败，已停止")
	}
	now, e := s.root.Lstat(raw)
	if e != nil || !os.SameFile(st, now) || now.Size() != old.Size || now.ModTime().UnixNano() != old.Time {
		return errors.New("备份期间目标变化，已停止")
	}
	return s.root.Rename(tmp, raw)
}
