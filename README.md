# 时录 · Chronometria

面向 Mac 时录 0.5 的多项目库服务端。首次建立一个管理员，关闭后续注册。每个项目库都有自己的身份证和长期配对码。客户端传输时使用绑定单个库的设备凭据。仓库只含服务端、测试、部署配置和说明，Mac 客户端独立安装。

## 1　Mac 上传到 GitHub

将源码解压至下载目录。不要把个人档案库作为 Git 仓库，也不要在 NAS 上已经运行过的目录执行上传。首次使用 GitHub CLI 时在 Mac 终端运行以下两条命令，按提示在浏览器中登录本人账号。已经安装 gh 可跳过第一行。

~~~sh
brew install gh
gh auth login --hostname github.com --git-protocol https --web
~~~

打开下载目录下的 Chronometria。确认里面有 Server、Dockerfile、compose.yaml 和隐藏目录 .github。下面的命令会在你自己的 GitHub 下新建私有仓库，无须提前建仓。若已经有同名仓库，请先改名或用 Git 将下面的文件提交到已有仓库。

~~~sh
cd ~/Downloads/Chronometria
git init -b main
git add .github/workflows/image.yml .dockerignore .gitignore Dockerfile README.md Server compose.yaml nginx.conf.example
git status --short
git commit -m "Initial Chronometria NAS server"
gh repo create Chronometria --private --source=. --remote=origin --push
~~~

如 Git 提示未设置作者，在这个目录执行 git config user.name "你的用户名" 和 git config user.email "你的GitHub提交邮箱"，再重新执行 commit 和创建仓库命令。GitHub 网页的 Actions → Chronometria 会自动测试并构建 linux/amd64、linux/arm64，成功后在运行摘要中复制实际镜像名。首次发布需允许 Actions 写入 Packages。工作流使用 GitHub 自动提供的 GITHUB_TOKEN，不要在仓库中写入个人令牌。

## 2　让 NAS 取得镜像

建议默认保持私有。GitHub 头像 → Settings → Developer settings → Personal access tokens → Tokens (classic)。新建有期限且只有 read:packages 权限的令牌。在 NAS 的 SSH 终端执行以下命令并在密码提示处粘贴令牌。切勿将令牌写进 YAML。绿联图形界面可能使用独立的镜像仓库凭据，遇到 unauthorized 可在图形界面添加 ghcr.io 凭据，或全程使用同一个 sudo docker compose 命令环境。

~~~sh
sudo docker login ghcr.io -u 你的GitHub用户名
sudo docker pull ghcr.io/你的小写用户名/chronometria:latest
~~~

可选做法是将 GitHub Packages 中这个容器包单独改为 Public。任何人都能下载镜像，请在接受这一点后再改。不要公开个人资料、私钥、运行数据和令牌。

## 3　配置绿联 Docker

建议把项目库集中在专用的父目录，例如 /volume1/Archives，管理员配置单独放在 /volume1/docker/Chronometria/data。项目库必须已存在。若你的路径是 /volume1/Uranometria，父目录实际上是整个 /volume1，挂载会使进程能接触整卷中该用户可读写的内容。建议改用下文的逐库挂载，避免整卷授权。不要把 docker 目录列为项目库。

在绿联 Docker → 项目 → 创建，项目名 chronometria，粘贴 compose.yaml 全文。替换 yourname、父目录 source、用户及组 ID、LIBRARIES。多个一级文件夹用英文逗号隔开，例如 Uranometria,冬夏,研究资料。只开放列出的库。增减时更新 Compose 并重建容器。名称不能含逗号、路径分隔符或前后空格。不存在的目录和符号链接会被拒绝。先建好 data，给普通账号读写 data 和选定项目库的权限。用 id -u 和 id -g 核实 UID 和 GID。首次建议先用两个无敏感内容的测试目录。

若各库直接放在 /volume1 或分散在多个位置，保留 /data 挂载，把 compose.yaml 中整个 /libraries 挂载项换成以下几项，按实际目录增删，并把 LIBRARIES 设为对应名称。目录必须预先存在。

~~~yaml
      - type: bind
        source: /volume1/Uranometria
        target: /libraries/Uranometria
        bind:
          create_host_path: false
      - type: bind
        source: /volume1/研究资料
        target: /libraries/研究资料
        bind:
          create_host_path: false
~~~

使用 SSH 也可把改好的 compose.yaml 单独放入 /volume1/docker/Chronometria 后运行以下命令。图形界面和命令行任选一种即可。

~~~sh
cd /volume1/docker/Chronometria
sudo docker compose pull
sudo docker compose up -d
sudo docker compose logs --tail 30
~~~

## 4　HTTPS 与注册

参考 nginx.conf.example 替换域名和证书路径。使用独立域名，将整个 / 反代给时录，保留 Authorization、查询参数和 POST、GET、PUT。旧版只转发 /v1 的配置需同时开放根路径。只对外开放 HTTPS 端口，18767 是同机内部明文 HTTP。Nginx 使用宿主机网络时上游为 http://127.0.0.1:18767。若 Nginx 为同机桥接容器，先执行 sudo docker network connect chronometria_net 你的Nginx容器名，并将上游换为 http://chronometria:18767。建议把该网络同时写入 Nginx 自己的 Compose，避免重建后脱离网络。

1. 启动后到 NAS 的 /volume1/docker/Chronometria/data/Setup.txt 读取一次性初始化码。该文件只应允许管理员读取。
2. 访问 https://你的域名:端口/，输入初始化码、账号、密码和确认密码。成功后删除初始化码文件，禁止第二次注册。网页展示注册状态，不提供文件管理或多人注册。
3. 进入目标项目库根目录，例如 /volume1/Archives/Uranometria/Chronometria.txt。第二行是库 ID，第三行 Pairing code 后面的是长期配对码。不要复制整行。它和 Setup.txt 用途不同。服务端索引、下载及上传都排除该保留文件名，请勿通过其他同步工具分享它。
4. Mac 时录 0.5 → 添加工作区 → 选择本地文件夹 → 时录服务端 → 公网 · Nginx HTTPS。输入同一个 HTTPS 地址、管理员账号、密码和该库配对码。选择整个 NAS 档案根目录，此处只表示刚配对的单个库。为下一个库重复添加工作区，更换本地文件夹和配对码。建议一个库用一个本地目录。首次注意核对同步方向。
5. 旧版设备需要重新配对。旧版客户端界面可能仍写着十分钟有效，新服务端的库配对码持续有效，需与管理员密码一起使用。不要使用旧版 -invite 命令。普通管理员拥有各库的配对能力，设备拿到的授权则只对应单个库。此版无其他用户角色。

## 5　维护

备份 data 和各库的身份文件。不要重命名已绑定目录，身份文件和服务端登记不一致时会拒绝启动。不要把一个库的身份证复制给另一个库。初次启动会在每个指定库创建身份文件，不会移动现有资料。已有同名文件时请先核对并另行备份。泄露时先停容器，将对应 Chronometria.txt 移到仅管理员可读且不在库中的备份位置，再启动容器。该库会生成新 ID 和新码，旧库设备凭据失效，需要重新配对。其他库不受影响。只移除 LIBRARIES 中的名称可暂时关闭库，重新加回仍保留原授权。

~~~sh
sudo docker exec Chronometria /chronometria -devices
sudo docker exec Chronometria /chronometria -revoke DEVICE_ID
sudo docker exec Chronometria /chronometria -revoke all
~~~

设备列表从左到右为设备 ID、UTC 时间和库 ID。撤销指定设备时替换 DEVICE_ID。最后一条会撤销所有库的全部设备。保留独立快照，应用旧版本目录不能代替备份。

后续将修改提交到 main 并推送，等待 Actions 完成，再在 NAS 对同一项目重新拉取镜像和部署。工作流也会发布 sha-提交哈希 标签，便于固定版本。
