# 时录 · Chronometria

**把自己的资料，安全地同步到自己的 NAS。**

时录（Chronometria）是一套私有云同步方案：Mac 上的「时录 0.5」客户端负责比较和传输文件，Chronometria 服务端运行在你的 NAS 上，负责保存档案、校验身份和记录版本。数据始终留在你的设备里，不经过任何第三方云服务。

它适合个人、家庭或小团队整理长期档案：你可以把 NAS 上的多个文件夹当作彼此独立的「项目库」，让不同设备只接触自己需要的那个库，并在每次写入前看清方向、留下旧版本。

---

## 目录

- [它能做什么](#它能做什么)
- [它是怎么工作的](#它是怎么工作的)
- [开始之前](#开始之前)
- [快速开始](#快速开始)
- [日常使用](#日常使用)
- [配置说明](#配置说明)
- [安全与备份](#安全与备份)
- [常见问题](#常见问题)
- [项目结构与开发](#项目结构与开发)

---

## 它能做什么

- **数据归自己所有**：服务端跑在自己的 NAS 上，客户端点对点连接你自己配置的 HTTPS 域名。
- **多项目库**：一个父目录下的每个一级文件夹都可以作为一个独立项目库，例如「Uranometria」「冬夏」「研究资料」。可以只开放其中几个。
- **按库授权**：每个项目库有自己的身份文件和长期配对码；一台设备配对后只获得那一个库的权限，互不影响。
- **先比较，再同步**：客户端先对比本地与 NAS 的差异，由你确认同步方向后才写入，不会在后台悄悄改动文件。
- **不静默删除**：同步只新增或覆盖，不会因为一端缺少文件就删除另一端的资料。
- **写入前留底**：覆盖已有文件前，旧版本会保存到服务端的 `data` 目录（以及客户端自己的版本目录），方便找回。
- **完整校验与原子写入**：文件以 SHA-256 校验完整性，先写入临时文件再替换目标，传输中断不会留下半截文件；服务端还会拒绝两端状态已经变化的覆盖操作。
- **单管理员、一次性注册**：首次启动生成一次性初始化码，注册管理员后注册入口永久关闭。
- **最小权限运行**：容器只读根文件系统、丢弃全部 Linux 能力、以普通用户运行，服务端口只监听本机回环地址，由 HTTPS 反向代理对外提供服务。

---

## 它是怎么工作的

整套系统由三部分组成：

| 部分 | 运行位置 | 作用 |
| --- | --- | --- |
| 时录 0.5（Mac 客户端） | 你的 Mac | 选择本地文件夹作为工作区，比较差异、确认方向并传输文件 |
| Chronometria 服务端 | NAS 的 Docker 容器 | 提供项目库索引、下载、上传接口，管理管理员账号与设备授权 |
| HTTPS 反向代理（如 Nginx） | NAS 或同机容器 | 将公网 HTTPS 请求转发给本机的时录服务端 |

数据流向大致如下：

```text
Mac「时录 0.5」工作区
        │  ① 对比（索引） ② 上传 / 下载（经 HTTPS + 设备凭据）
        ▼
Nginx HTTPS 反向代理
        │
        ▼
Chronometria 容器 ──► /libraries/<项目库>   你的档案文件
        │
        └──────────────► /data              密钥、账号、索引、旧版本
```

**几个关键概念：**

- **项目库（Library）**：`/libraries` 下的一个一级文件夹，例如 `/volume1/Archives/Uranometria`。首次启动时，服务端会在库根目录创建一个保留文件 `Chronometria.txt`，其中包含库 ID 和长期配对码。该文件不会被索引、下载或上传，也不应通过其他方式分享。
- **初始化码**：首次启动时生成在 `data/Setup.txt`，只用于注册首位管理员，注册成功后应删除文件。
- **配对码**：每个项目库一份，长期有效。配对时需要同时提供管理员账号、密码和该库的配对码；成功后设备获得只属于该库的设备凭据。
- **同步基线**：客户端在本地保存每个工作区上次同步后的文件指纹，用来判断某个文件是「一方更新」「双方一致」还是「两端都改了」，从而给出可靠的同步建议。

> Mac 客户端「时录 0.5」独立分发、独立安装（需要 macOS 14 或更高版本），不在本仓库中。本仓库包含服务端、测试、部署配置和说明文档。

---

## 开始之前

你需要准备：

1. **一台 Mac**，安装「时录 0.5」客户端。
2. **一台支持 Docker Compose 的 NAS**。下文以绿联 NAS 为例，群晖、威联通等只要支持 Docker Compose 也可参照调整路径。
3. **一个 GitHub 账号**。GitHub Actions 会自动测试代码并构建多架构（amd64 / arm64）容器镜像，镜像发布到 GitHub Container Registry（GHCR）。
4. **一个独立域名和 TLS 证书**，以及运行在 NAS 上的 Nginx（或其他反向代理）。时录服务端只监听 `127.0.0.1:18767`，对外必须通过 HTTPS 访问。

---

## 快速开始

### 1. 把项目放到 GitHub，让 Actions 构建镜像

1. 在 GitHub 上新建一个**私有**仓库（也可以使用 `gh repo create`，见下方命令）。
2. 将本仓库推送到该仓库（注意不要提交个人档案、NAS 运行数据，以及 `Setup.txt`、`Chronometria.txt`、`account.json`、`identity.json` 等敏感文件，`.gitignore` 已默认排除）。
3. 打开仓库的 **Actions → Chronometria**。工作流会自动执行测试，并构建 `linux/amd64` 与 `linux/arm64` 镜像推送到：

   ```text
   ghcr.io/你的小写用户名/chronometria:latest
   ghcr.io/你的小写用户名/chronometria:sha-<提交哈希>
   ```

   构建完成后，运行摘要里也会显示实际镜像地址。首次发布如果提示权限不足，请到仓库 Settings → Actions → General 确认工作流可以写入 Packages；工作流使用 GitHub 自动提供的 `GITHUB_TOKEN`，不要把个人令牌写进仓库。

使用 GitHub CLI 创建私有仓库并推送：

```sh
cd Chronometria
git init -b main
git add .github/workflows/image.yml .dockerignore .gitignore Dockerfile README.md Server compose.yaml nginx.conf.example
git status --short
git commit -m "Initial Chronometria NAS server"
gh repo create Chronometria --private --source=. --remote=origin --push
```

> 建议不要把本地构建出来的 `.app` 应用包、`.DS_Store` 或个人数据目录放进这个仓库。只需要提交上面列出的服务端和部署文件。

### 2. 让 NAS 取得镜像

建议镜像保持私有。到 GitHub 头像 → **Settings → Developer settings → Personal access tokens → Tokens (classic)**，新建一个设有有效期、且只勾选 `read:packages` 权限的令牌。然后在 NAS 的 SSH 终端登录镜像仓库（密码提示处粘贴令牌，**切勿把令牌写进 YAML**）：

```sh
sudo docker login ghcr.io -u 你的GitHub用户名
sudo docker pull ghcr.io/你的小写用户名/chronometria:latest
```

> 绿联图形界面可能使用独立的镜像仓库凭据。如果遇到 `unauthorized`，可以在图形界面中添加 ghcr.io 凭据，或者全程使用同一个 `sudo docker compose` 命令环境。
>
> 也可以选择在 GitHub Packages 中把该容器包单独设为 Public，这样任何人都能拉取镜像；请确认接受这一点再修改，不要公开个人资料、私钥、运行数据和令牌。

### 3. 部署到 NAS

建议把项目库集中在一个专用的父目录中，例如 `/volume1/Archives`，管理员配置单独放在 `/volume1/docker/Chronometria/data`。**项目库目录必须事先存在。**

> 注意：如果你的项目库直接放在 `/volume1/Uranometria` 这类位置，那么父目录实际上是整个 `/volume1`，整卷挂载会让进程接触该用户可读写的全部内容。建议使用下文的逐库挂载方式，避免整卷授权。不要把 `docker` 目录列为项目库。

#### 方式 A：在绿联 Docker 图形界面创建项目

1. 打开 **Docker → 项目 → 创建**，项目名填 `chronometria`，粘贴 `compose.yaml` 全文。
2. 按实际情况替换：
   - `image` 中的 `yourname`：你的 GitHub 用户名（小写）；
   - 父目录 `source`（示例为 `/volume1/Archives`）；
   - `user` 中的 UID 和 GID（用 `id -u` 和 `id -g` 核实）；
   - `LIBRARIES`：要开放的一级文件夹名，多个用英文逗号分隔，例如 `Uranometria,冬夏,研究资料`。名称不能包含逗号、路径分隔符或前后空格。
3. 先创建好 `data` 目录，并给运行容器的普通账号授予 `data` 和所选项目库的读写权限。
4. 首次部署建议先用两个不含敏感内容的测试目录验证流程。

如果各项目库直接放在 `/volume1` 或分散在多个位置，保留 `/data` 挂载，把 `compose.yaml` 中整个 `/libraries` 挂载项替换为逐库挂载，并把 `LIBRARIES` 设为对应名称：

```yaml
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
```

#### 方式 B：使用 SSH 命令行

把修改好的文件和 `compose.yaml` 放入 `/volume1/docker/Chronometria`，然后执行：

```sh
cd /volume1/docker/Chronometria
sudo docker compose pull
sudo docker compose up -d
sudo docker compose logs --tail 30
```

图形界面和命令行任选一种即可。不存在的目录和符号链接会被拒绝；以后增减项目库时，更新 Compose 配置并重建容器即可。

### 4. 配置 HTTPS 反向代理

参考仓库中的 [`nginx.conf.example`](nginx.conf.example)，替换域名、证书路径和端口。要点：

- 使用**独立域名**，将整个 `/` 反向代理给时录服务端，保留 `Authorization` 请求头、查询参数以及 `POST`、`GET`、`PUT` 方法。旧版只转发 `/v1` 的配置需要同时开放根路径。
- 只对外开放 HTTPS 端口；`18767` 是仅供本机使用的明文 HTTP 端口。
- 大文件上传需要调大请求体上限（示例为 `client_max_body_size 32g`），并关闭请求/响应缓冲、延长读写超时。
- Nginx 使用宿主机网络时，上游地址为 `http://127.0.0.1:18767`。
- 如果 Nginx 是同机桥接容器，先执行 `sudo docker network connect chronometria_net 你的Nginx容器名`，并把上游改为 `http://chronometria:18767`。建议把该网络同时写入 Nginx 自己的 Compose，避免重建后脱离网络。

### 5. 首次注册管理员

1. 启动后到 NAS 的 `/volume1/docker/Chronometria/data/Setup.txt` 读取一次性初始化码。该文件应只允许管理员读取。
2. 浏览器访问 `https://你的域名:端口/`，输入初始化码、管理员账号、密码（至少 14 个字符）和确认密码。
3. 注册成功后注册入口自动关闭，请删除 `Setup.txt`。网页只展示注册状态，不提供文件管理或多人注册。

### 6. 在 Mac 客户端配对工作区

1. 进入目标项目库根目录，例如 `/volume1/Archives/Uranometria/Chronometria.txt`。第二行是库 ID，第三行 `Pairing code:` 后面的是**长期配对码**——只复制冒号后面的那串字符，不要复制整行。它和 `Setup.txt` 用途不同。
2. 打开 Mac「时录 0.5」→ **添加工作区** → 选择本地文件夹 → **时录服务端** → **公网 · Nginx HTTPS**。
3. 填入同一个 HTTPS 地址、管理员账号、密码和该库配对码。客户端界面中「选择整个 NAS 档案根目录」表示刚配对的**单个**项目库。
4. 如果有多个项目库，为每个库重复添加工作区，更换本地文件夹和配对码。建议一个库对应一个本地目录。

> 首次同步前请核对同步方向和差异列表，确认无误后再执行。

---

## 日常使用

- 打开已配对的工作区时，客户端会分别扫描本地文件夹和对应的 NAS 项目库，并列出每个文件的比较结果。
- 你可以选择把本地变化上传到 NAS，或把 NAS 的变化下载到本地；只有确认后才会实际传输。写入前客户端会再次核对文件指纹，如果两端在比较后发生变化，会停止并提示重新比较。
- 目录结构也会同步；如果两端出现仅大小写不同的同名路径、符号链接或文件/目录类型冲突，会拒绝操作并提示核对。
- 单个文件大小上限为 32 GiB。
- 覆盖文件前，旧版本会保存在服务端 `data/libraries/.../Versions/` 和客户端本地版本目录中；这属于额外保险，不能替代独立备份。

---

## 配置说明

`compose.yaml` 中主要配置项：

| 配置 | 说明 |
| --- | --- |
| `image` | 镜像地址，形如 `ghcr.io/你的小写用户名/chronometria:latest`，生产环境也可固定为 `sha-<提交哈希>` 标签 |
| `user` | 运行容器的 UID:GID，必须对 `data` 和所选项目库有读写权限 |
| `LIBRARIES` | 开放的顶级项目库目录名，英文逗号分隔；只开放列出的库 |
| `/data` 挂载 | 管理员账号、密钥、索引、同步基线和旧版本；必须与项目库分开，不能位于任何项目库内部 |
| `/libraries` 挂载 | 项目库所在父目录或逐库挂载；项目库目录必须预先存在 |
| `127.0.0.1:18767:18767` | 只监听本机回环地址，由 Nginx 反向代理对外提供 HTTPS |
| `read_only: true`、`cap_drop: [ALL]`、`no-new-privileges` | 容器最小权限加固 |

容器默认以多项目库模式启动（`/chronometria -libraries -root /libraries -state /data`）。

---

## 安全与备份

- **定期备份 `data` 目录和各个项目库中的 `Chronometria.txt`。** 另外也建议保留独立的文件快照；应用内旧版本目录不能代替备份。
- **不要重命名已绑定的项目库目录**：身份文件与服务端登记不一致时，容器会拒绝启动，而不是覆盖原文件。
- **不要把同一个库的身份文件复制给另一个库。** 初次启动只会在指定项目库中创建 `Chronometria.txt`，不会移动现有资料；如果目录里已有同名文件，请先核对并另行备份。
- **不要分享 `Chronometria.txt`**：服务端索引、下载和上传都会排除该保留文件名，但如果你通过其他同步工具分享整个目录，是否包含它取决于那个工具。
- **配对码泄露时**：先停止容器，把对应项目库的 `Chronometria.txt` 移到仅管理员可读、且不在项目库中的备份位置，再启动容器。该库会生成新的库 ID 和配对码，旧设备凭据失效，需要重新配对；其他库不受影响。
- **暂时关闭某个库**：从 `LIBRARIES` 中移除名称即可，重新加回后原有设备授权仍然保留。
- **只对外开放 HTTPS**，不要在公网暴露 `18767`，也不要将 `data` 目录挂载到项目库或通过其他工具分享。

---

## 常见问题

**Q：忘记管理员密码怎么办？**
可以在 NAS 上重置单用户账号（会同时取消所有旧设备授权，设备需要重新配对）：

```sh
printf '至少14个字符的新密码\n' | sudo docker exec -i Chronometria /chronometria -account 新账号名
```

密码长度为 14 至 512 字节。

**Q：如何查看和撤销已配对设备？**

```sh
sudo docker exec Chronometria /chronometria -devices
sudo docker exec Chronometria /chronometria -revoke 设备ID
sudo docker exec Chronometria /chronometria -revoke all
```

设备列表从左到右依次为设备 ID、UTC 配对时间和所属库 ID。把 `设备ID` 替换为实际值；最后一条会撤销所有库的全部设备。撤销后也可以把对应库的 `Chronometria.txt` 移走再启动容器，以轮换该库的配对码。

**Q：旧版客户端提示配对码十分钟有效？**
旧版设备需要重新配对。旧版客户端界面可能仍写着十分钟有效，但新服务端的库配对码是长期有效的，需要与管理员账号密码一起使用。不要使用旧版 `-invite` 命令。管理员可以配对各个库，而设备拿到的授权只对应单个库；此版本没有其他用户角色。

**Q：提示 `unauthorized` 或拉不到镜像？**
确认镜像名中的 GitHub 用户名已改为小写、已用带 `read:packages` 权限的令牌登录 `ghcr.io`，并且 NAS 图形界面与命令行使用同一套镜像仓库凭据。

**Q：容器启动报“身份文件与 data 不匹配”或“库不存在或是链接”？**
检查项目库目录是否真实存在而非符号链接、是否被重命名，以及该目录中的 `Chronometria.txt` 是否与 `data` 中登记的信息一致。请先备份，不要直接删除或覆盖。

**Q：如何更新服务端？**
把修改提交到 `main` 并推送，等待 GitHub Actions 完成，然后在 NAS 上对同一个 Compose 项目重新拉取镜像并部署（`sudo docker compose pull && sudo docker compose up -d`）。工作流同时发布 `sha-提交哈希` 标签，便于固定版本。

**Q：同步时会不会删除本地或 NAS 的文件？**
不会。同步只新增或覆盖目标文件，不会因为另一端缺少文件而删除；源文件不存在时也会报错停止。需要删除文件时，请在确认目标状态后自行处理。

---

## 项目结构与开发

```text
Chronometria/
├── .github/workflows/image.yml   # 测试 + 构建并推送多架构镜像
├── Server/                       # Go 服务端源码与测试
│   ├── main.go                   # 入口、子命令（client、设备管理等）
│   ├── hub.go                    # 多项目库路由、首次注册网页、配对
│   ├── auth.go                   # 单管理员账号、设备凭据、网关
│   ├── network.go                # HTTP API、TLS 身份、客户端连接
│   ├── storage.go                # 安全文件存储、原子写入、旧版本
│   ├── sync.go                   # 三向比较与同步逻辑
│   └── *_test.go                 # 自动化测试
├── Dockerfile                    # 多阶段构建，生成无依赖的 scratch 镜像
├── compose.yaml                  # 绿联 NAS 部署示例
├── nginx.conf.example            # HTTPS 反向代理示例
└── README.md
```

本地运行测试（需要 Go）：

```sh
cd Server
go test -race ./...
go vet ./...
```

服务端二进制通过环境变量和命令行参数配置：`-libraries -root /libraries -state /data` 为多项目库模式；另有 `-devices`、`-revoke`、`-account`、`-pair` 等维护参数，以及供旧版单库模式使用的 `-proxy`、`-invite` 等选项。
