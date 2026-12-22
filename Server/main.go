package main

import (
	"flag"
	"fmt"
	"io"
	"log"
	"net/http"
	"os"
	"strings"
	"syscall"
	"time"
)

func main() {
	syscall.Umask(0077)
	if len(os.Args) > 1 && os.Args[1] == "client" {
		client()
		return
	}
	root := flag.String("root", "/archive", "服务端档案根目录")
	state := flag.String("state", "/data", "密钥、索引、旧版本")
	listen := flag.String("listen", ":18767", "HTTPS 监听地址")
	pair := flag.Bool("pair", false, "在受信终端显示配对码")
	proxy := flag.Bool("proxy", false, "仅放在可信 Nginx 后面使用")
	user := flag.String("account", "", "初始化或重置单用户账号，从标准输入读取密码")
	issue := flag.Bool("invite", false, "创建十分钟内可用一次的配对码")
	devices := flag.Bool("devices", false, "列出已配对设备")
	revoke := flag.String("revoke", "", "撤销设备 ID 或 all")
	multi := flag.Bool("libraries", false, "Chronometria 多库模式")
	flag.Parse()
	if e := os.MkdirAll(*state, 0700); e != nil {
		log.Fatal(e)
	}
	if *user != "" {
		input, e := io.ReadAll(io.LimitReader(os.Stdin, 514))
		if e != nil {
			log.Fatal(e)
		}
		if e = setAccount(*state, *user, strings.TrimRight(string(input), "\r\n")); e != nil {
			log.Fatal(e)
		}
		fmt.Println("已设置账号。旧设备授权已取消。")
		return
	}
	if *issue {
		code, e := invite(*state)
		if e != nil {
			log.Fatal(e)
		}
		fmt.Println(code)
		return
	}
	if *devices || *revoke != "" {
		e := accountFile(*state, *revoke != "", func(a *account) error {
			if *devices {
				for k, v := range a.Devices {
					fmt.Println(k, v.Created.Format(time.RFC3339), v.Library)
				}
				return nil
			}
			if *revoke == "all" {
				a.Devices = nil
				a.Invite = ""
			} else {
				if _, ok := a.Devices[*revoke]; !ok {
					return fmt.Errorf("设备不存在")
				}
				delete(a.Devices, *revoke)
			}
			return nil
		})
		if e != nil {
			log.Fatal(e)
		}
		return
	}
	if *pair {
		var id Identity
		if load(*state+"/identity.json", &id) != nil || id.Secret == "" {
			log.Fatal("请先启动服务")
		}
		fmt.Println(id.code())
		return
	}
	a, e := validateRoot(*root)
	if e != nil {
		log.Fatal(e)
	}
	d, e := validateRoot(*state)
	if e != nil || nested(a, d) {
		log.Fatal("数据和档案目录必须分开")
	}
	if *multi {
		h, err := newHub(a, d, os.Getenv("LIBRARIES"))
		if err != nil {
			log.Fatal(err)
		}
		log.Print("Chronometria 已启动。首次注册请读取 data/Setup.txt")
		srv := http.Server{Addr: *listen, Handler: h, ReadHeaderTimeout: 10 * time.Second, ReadTimeout: 30 * time.Minute, WriteTimeout: 30 * time.Minute, IdleTimeout: 60 * time.Second, MaxHeaderBytes: 64 << 10}
		log.Fatal(srv.ListenAndServe())
	}
	s, e := openStore(a, d)
	if e != nil {
		log.Fatal(e)
	}
	defer s.root.Close()
	if *proxy {
		if e := accountFile(d, false, configured); e != nil {
			log.Fatal(e)
		}
		srv := http.Server{Addr: *listen, Handler: gateway(s, d), ReadHeaderTimeout: 10 * time.Second, ReadTimeout: 30 * time.Minute, WriteTimeout: 30 * time.Minute, IdleTimeout: 60 * time.Second, MaxHeaderBytes: 64 << 10}
		log.Print("时录反向代理后端就绪 ", *listen)
		log.Fatal(srv.ListenAndServe())
	}
	id, e := identity(d)
	if e != nil {
		log.Fatal(e)
	}
	srv := http.Server{Addr: *listen, Handler: api(s, id.Secret), TLSConfig: id.tlsConfig(), ReadHeaderTimeout: 10 * time.Second, IdleTimeout: 60 * time.Second, MaxHeaderBytes: 64 << 10}
	log.Print("时录后台就绪 ", *listen)
	log.Fatal(srv.ListenAndServeTLS("", ""))
}
