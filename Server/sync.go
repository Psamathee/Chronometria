package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"shilu/internal/text/unicode/norm"
	"sort"
	"strings"
)

type Action struct {
	Path   string `json:"path"`
	Local  string `json:"local"`
	Remote string `json:"remote"`
}
type Row struct {
	Action
	State    string `json:"state"`
	Dir      bool   `json:"dir"`
	Size     int64  `json:"size"`
	Seconds  int64  `json:"seconds"`
	Physical string `json:"physical"`
}
type Request struct {
	User, Password, Invite, Project string
	Local                           string   `json:"local"`
	NAS                             string   `json:"nas"`
	Code                            string   `json:"code"`
	Folder                          string   `json:"folder"`
	Command                         string   `json:"command"`
	Direction                       string   `json:"direction"`
	Actions                         []Action `json:"actions"`
	Full                            bool     `json:"full"`
}
type Result struct {
	Token   string   `json:"token,omitempty"`
	Rows    []Row    `json:"rows"`
	Folders []string `json:"folders"`
	Done    int      `json:"done"`
	Error   string   `json:"error"`
	Offline string   `json:"offline"`
	Backup  string   `json:"backup"`
}

func classify(l, r Item, base string) string {
	switch {
	case l.Hash == "":
		return "remote"
	case r.Hash == "":
		return "local"
	case l.Dir != r.Dir:
		return "type"
	case l.Hash == r.Hash:
		return "same"
	case base == "":
		return "different"
	case l.Hash == base:
		return "down"
	case r.Hash == base:
		return "up"
	default:
		return "both"
	}
}
func compare(left, right Tree, ledger map[string]string) ([]Row, error) {
	keys := map[string]string{}
	for _, tree := range []Tree{left, right} {
		for k := range tree {
			low := strings.ToLower(k)
			if old, ok := keys[low]; ok && old != k {
				return nil, fmt.Errorf("两端路径大小写不一致，请先核对 %s 和 %s", old, k)
			}
			keys[low] = k
		}
	}
	rows := make([]Row, 0, len(keys))
	for _, k := range keys {
		l, r := left[k], right[k]
		v := l
		if v.Hash == "" {
			v = r
		}
		st := classify(l, r, ledger[k])
		if st == "same" {
			ledger[k] = l.Hash
		}
		rows = append(rows, Row{Action: Action{k, l.Hash, r.Hash}, State: st, Dir: v.Dir, Size: v.Size, Seconds: v.Time / 1e9, Physical: l.Raw})
	}
	sort.Slice(rows, func(i, j int) bool { return rows[i].Path < rows[j].Path })
	return rows, nil
}
func nested(a, b string) bool {
	a = strings.ToLower(norm.NFC.String(filepath.Clean(a)))
	b = strings.ToLower(norm.NFC.String(filepath.Clean(b)))
	return a == b || strings.HasPrefix(b, a+"/") || strings.HasPrefix(a, b+"/")
}
func validateRoot(p string) (string, error) {
	if !filepath.IsAbs(p) || p == "/" {
		return "", errors.New("请选择明确的工作区目录")
	}
	actual, e := filepath.EvalSymlinks(p)
	if e != nil {
		return "", e
	}
	if actual == "/" {
		return "", errors.New("不允许使用系统根目录")
	}
	return actual, nil
}
func (q Request) run(state string) (out Result, err error) {
	out.Rows = []Row{}
	out.Folders = []string{}
	var other Peer
	var right Tree
	var left *Storage
	var prefix string
	if q.Command == "register" {
		r, e := publicRemote(q.NAS, "", "")
		if e != nil {
			return out, e
		}
		out.Token, e = r.register(pairing{q.User, q.Password, q.Invite})
		return out, e
	}
	switch q.Command {
	case "folders", "scan", "apply", "refresh":
	default:
		return out, errors.New("未知请求")
	}
	if q.Command != "folders" {
		if q.Local, err = validateRoot(q.Local); err != nil {
			return
		}
		if nested(q.Local, state) {
			return out, errors.New("本地工作区与时录数据目录不能重叠")
		}
	}
	if q.Folder != "" {
		if !valid(q.Folder) {
			return out, invalidPath
		}
		prefix = q.Folder + "/"
	}
	d := filepath.Join(state, "Pairs", key(q.Local+"|"+q.NAS+"|"+q.Folder+"|"+q.Code))
	if err = os.MkdirAll(d, 0700); err != nil {
		return
	}
	if q.Command != "folders" {
		left, err = openStore(q.Local, filepath.Join(d, "Local"))
		if err != nil {
			return
		}
		defer left.root.Close()
		out.Backup = filepath.Join(d, "Local", "Versions")
	}
	if q.Command == "refresh" {
		if q.Project != "" && (!valid(q.Project) || strings.Contains(q.Project, "/")) {
			return out, invalidPath
		}
		files, e := left.scanProject(q.Project)
		if e != nil {
			return out, e
		}
		out.Rows, e = compare(files, Tree{}, map[string]string{})
		return out, e
	}
	if strings.HasPrefix(q.NAS, "https://") {
		other, err = connect(q.NAS, q.Code, d)
	} else if q.NAS != "" {
		var na string
		na, err = validateRoot(q.NAS)
		if err == nil {
			if nested(na, state) || (q.Local != "" && nested(q.Local, na)) {
				return out, errors.New("两端目录不能相同、互相嵌套或包含应用数据目录")
			}
			dev, e := openStore(na, filepath.Join(d, "NAS"))
			err = e
			if e == nil {
				other = dev
				defer dev.root.Close()
			}
		}
	} else {
		err = errors.New("尚未配对 NAS")
	}
	if err == nil {
		right, err = other.scan(q.Full)
	}
	if q.Command == "folders" {
		if err != nil {
			return
		}
		for k, v := range right {
			if v.Dir && !strings.Contains(k, "/") {
				out.Folders = append(out.Folders, k)
			}
		}
		sort.Strings(out.Folders)
		return
	}
	if err == nil && prefix != "" && !right[q.Folder].Dir {
		err = errors.New("所选 NAS 工作区已不存在，请核对挂载")
	}
	cache := filepath.Join(d, "last.json")
	if err != nil {
		if q.Command == "apply" {
			return out, err
		}
		out.Offline = err.Error()
		right = Tree{}
		_ = load(cache, &right)
		err = nil
	} else {
		subset := Tree{}
		for k, v := range right {
			if strings.HasPrefix(k, prefix) {
				subset[strings.TrimPrefix(k, prefix)] = v
			}
		}
		right = subset
	}
	local, e := left.scan(q.Full)
	if e != nil {
		return out, e
	}
	ledger := map[string]string{}
	baseFile := filepath.Join(d, "baseline.json")
	if e = load(baseFile, &ledger); e != nil {
		return out, e
	}
	if ledger == nil {
		ledger = map[string]string{}
	}
	rows, e := compare(local, right, ledger)
	if e != nil {
		return out, e
	}
	if out.Offline != "" {
		out.Rows = rows
		return out, nil
	}
	if q.Command == "apply" {
		if q.Direction != "up" && q.Direction != "down" {
			return out, errors.New("请选择同步方向")
		}
		sort.Slice(q.Actions, func(i, j int) bool { return q.Actions[i].Path < q.Actions[j].Path })
		for _, act := range q.Actions {
			k := act.Path
			l, r := local[k], right[k]
			if !valid(k) || act.Local != l.Hash || act.Remote != r.Hash {
				return out, fmt.Errorf("两端状态已改变，未继续写入 %s", k)
			}
			if l.Hash == r.Hash {
				continue
			}
			s, t := Peer(left), other
			src, target := l, r
			from, to := k, prefix+k
			if q.Direction == "down" {
				s, t = other, left
				from, to = to, from
				src, target = r, l
			}
			if src.Hash == "" || target.Hash != "" && src.Dir != target.Dir {
				return out, fmt.Errorf("源不存在或类型不兼容 %s", k)
			}
			var body io.Reader = bytes.NewReader(nil)
			var f *os.File
			if !src.Dir {
				f, e = s.get(from, src.Hash)
				if e != nil {
					return out, fmt.Errorf("%s · %w", k, e)
				}
				body = f
			}
			e = t.put(to, src, target.Hash, body)
			if f != nil {
				f.Close()
			}
			if e != nil {
				return out, fmt.Errorf("处理 %s 失败 · %w", k, e)
			}
			if q.Direction == "down" {
				src.Raw = k
				local[k] = src
			} else {
				right[k] = src
			}
			ledger[k] = src.Hash
			out.Done++
			if out.Done%50 == 0 {
				if e = saveFile(baseFile, ledger); e != nil {
					return out, e
				}
			}
		}
		rows, e = compare(local, right, ledger)
		if e != nil {
			return out, e
		}
	}
	out.Rows = rows
	if e = saveFile(cache, right); e != nil {
		return out, e
	}
	return out, saveFile(baseFile, ledger)
}

var invalidPath = errors.New("无效的 NAS 工作区")

func client() {
	var q Request
	var out Result
	e := json.NewDecoder(os.Stdin).Decode(&q)
	if e == nil {
		home, _ := os.UserHomeDir()
		st := filepath.Join(home, "Library", "Application Support", "ShiluDesk")
		if os.Getenv("SHILU_STATE") != "" {
			st = os.Getenv("SHILU_STATE")
		}
		out, e = q.run(st)
	}
	if e != nil {
		out.Error = e.Error()
	}
	if out.Rows == nil {
		out.Rows = []Row{}
	}
	if out.Folders == nil {
		out.Folders = []string{}
	}
	json.NewEncoder(os.Stdout).Encode(out)
}
