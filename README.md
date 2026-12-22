<a id="zh"></a>
<p align="center">
  <a href="#zh"><img src="https://img.shields.io/badge/中文版-175e4c?style=for-the-badge" alt="中文版"></a>
  <a href="#en"><img src="https://img.shields.io/badge/English-52665d?style=for-the-badge" alt="English"></a>
</p>

# 时录 · Chronometria

**把自己的资料，安全地同步到自己的 NAS。**

时录（Chronometria）是一套私有云同步与文档整理方案：Mac 上的「时录 0.5」客户端负责浏览、整理、比较和传输文件，Chronometria 服务端运行在你自己的 NAS 上，负责保存档案、校验身份和记录旧版本。数据始终留在你的设备里，不经过任何第三方云服务。

> **平台说明**：客户端目前仅开发了 macOS 版本（需要 macOS 14 或更高版本），Windows、Linux 以及浏览器网页客户端暂未提供。没有服务端也可以只使用客户端的本地模式。

---

## 目录

- [功能特色](#功能特色)
- [它是怎么工作的](#它是怎么工作的)
- [Mac 客户端使用](#mac-客户端使用)
- [服务端部署](#服务端部署)
- [配置说明](#配置说明)
- [维护与安全](#维护与安全)
- [常见问题](#常见问题)

---

## 功能特色

- **本地模式可用**：不部署服务端时，客户端可以单独管理本地工作区；之后也可以随时关联 NAS。
- **数据归自己所有**：服务端跑在自己的 NAS 上，客户端通过你自己配置的 HTTPS 域名连接。
- **多项目库**：NAS 上一个父目录下的每个一级文件夹都可以作为一个独立项目库，可以只开放其中几个。
- **按库授权**：每个项目库有自己的身份文件和长期配对码；一台设备配对后只获得那一个库的权限，互不影响。
- **先比较，再同步**：客户端先对比本地与 NAS 的差异，由你勾选文件并确认同步方向后才写入，不会在后台悄悄改动文件。
- **不静默删除**：同步只新增或覆盖，不会因为一端缺少文件就删除另一端的资料；目标端多出来的文件也不会被删除。
- **写入前留底**：覆盖已有文件前，旧版本会保存到服务端 `data` 目录（以及客户端本地的版本目录），方便找回。
- **完整校验与原子写入**：文件以 SHA-256 校验完整性，先写入临时文件再替换目标，传输中断不会留下半截文件；如果两端状态在比较后发生变化，会停止操作并提示重新比较。
- **单管理员、一次性注册**：首次启动生成一次性初始化码，注册管理员后注册入口永久关闭。
- **最小权限运行**：容器只读根文件系统、丢弃全部 Linux 能力、以普通用户运行，服务端口只监听本机回环地址，由 HTTPS 反向代理对外提供服务。

---

## 它是怎么工作的

整套系统由三部分组成：

| 部分 | 运行位置 | 作用 |
| --- | --- | --- |
| 时录 0.5（Mac 客户端） | 你的 Mac | 打开本地工作区，比较差异、确认方向并传输文件 |
| Chronometria 服务端 | NAS 的 Docker 容器 | 提供项目库索引、下载、上传接口，管理管理员账号与设备授权 |
| HTTPS 反向代理（如 Nginx） | NAS 或同机容器 | 将 HTTPS 请求转发给本机的时录服务端 |

```text
Mac「时录 0.5」工作区
        │  ① 对比索引  ② 上传 / 下载（经 HTTPS + 设备凭据）
        ▼
Nginx HTTPS 反向代理
        │
        ▼
Chronometria 容器 ──► /libraries/<项目库>   你的档案文件
        │
        └──────────────► /data              密钥、账号、索引、旧版本
```

**几个关键概念：**

- **项目库（Library）**：`/libraries` 下的一个一级文件夹，例如 `/volume1/Archives/LibraryA`。首次启动时，服务端会在库根目录创建一个保留文件 `Chronometria.txt`，其中包含库 ID 和长期配对码。该文件不会被索引、下载或上传，也不应通过其他方式分享。
- **初始化码**：首次启动时生成在 `data/Setup.txt`，只用于注册首位管理员，注册成功后应删除该文件。
- **配对码**：每个项目库一份，长期有效。配对时需要同时提供管理员账号、密码和该库的配对码；成功后设备获得只属于该库的设备凭据。
- **同步基线**：客户端在本地保存每个工作区上次同步后的文件指纹，用来判断文件是「本地已改」「NAS 已改」还是「双方已改」，从而给出可靠的同步建议。

> Mac 客户端「时录 0.5」独立分发、独立安装，不在本仓库中。本仓库包含服务端、部署配置和说明文档。

---

## Mac 客户端使用

### 安装与启动

在 Mac 上安装「时录 0.5」（要求 macOS 14 或更高版本），打开后通过**添加工作区**开始使用。每个工作区对应一个本地项目文件夹。

客户端除了同步，还提供文档浏览与预览、搜索、标签筛选、版本整理、文件标注与备注等整理功能；这些功能在本地模式下即可使用。

### 模式一：本地模式（不需要服务端）

不部署 NAS 服务端也能完整使用客户端来管理本地资料：

1. 点击**添加工作区**，选择**本地工作区**。
2. 选取 Mac 上的一个文件夹，或者新建本地项目文件夹。
3. 之后即可在这个工作区里浏览、筛选、预览和整理文件；文件只保存在本机。
4. 以后需要同步时，可以在**工作区设置**里再关联 NAS。

如果 NAS 已经通过 Finder 挂载到本机，也可以直接选择已挂载的 NAS 文件夹作为关联目标，此时相当于在两个本地文件夹之间比较和同步，同样不需要运行 Chronometria 服务端。

本地模式下的修改不会自动上传；删除和覆盖等操作由你在客户端中确认，客户端也会保留必要的本地版本。

### 模式二：连接时录服务端

已经部署好 Chronometria 服务端后，可以按照以下步骤创建联网工作区：

1. 先按[服务端部署](#服务端部署)完成 NAS 配置与管理员注册。
2. 进入目标项目库根目录，例如 `/volume1/Archives/LibraryA/Chronometria.txt`。第二行是库 ID，第三行 `Pairing code:` 后面的是**长期配对码**——只复制冒号后面的那串字符，不要复制整行。它和 `Setup.txt` 里的初始化码用途不同。
3. 打开「时录 0.5」→ **添加工作区** → 选择本地文件夹 → 选择**时录服务端** → **公网 · Nginx HTTPS**。
4. 填入同一个 HTTPS 地址（例如 `https://chrono.example.com:8443`，不带路径）、管理员账号、密码和该库配对码。客户端界面中的「整个 NAS 档案根目录」表示刚配对的**单个**项目库，而不是整台 NAS。
5. 如果有多个项目库，为每个库重复添加工作区，更换本地文件夹和配对码。建议一个库对应一个本地目录。

> 旧版客户端界面可能仍显示「10 分钟有效」或「旧版局域网直连」。新服务端的库配对码长期有效，需与管理员账号密码一起使用；旧版设备需要重新配对，请勿再使用旧版 `-invite` 命令。

### 比较与同步

- 打开已配对的工作区或点击**重新比较工作区**，客户端会扫描本地文件夹和对应的 NAS 项目库，列出每个文件的比较结果：**两端一致**、**仅本地**、**仅 NAS**、**本地已改**、**NAS 已改**、**双方已改**、**内容不同**、**类型冲突**等。
- 你可以勾选需要同步的文件，并选择同步方向（上传到 NAS 或下载到本地）。**双方都改过或无法判断新旧的文件默认跳过**，需要你核对后再决定。
- 只有确认后才会实际传输；每次传输前客户端都会再次校验文件指纹。如果两端状态在比较后发生变化，会停止并提示重新比较。
- 目录结构也会同步；如果两端出现仅大小写不同的同名路径、符号链接或文件/目录类型冲突，会拒绝操作并提示核对。
- 单个文件大小上限为 32 GiB。
- 覆盖文件前，旧版本会保存在服务端 `data/libraries/.../Versions/` 和客户端本地版本目录中；这属于额外保险，不能替代独立备份。
- 同步不会删除文件：本地或 NAS 上多出来的文件不会被另一端删除，需要删除时请自行确认后处理。

---

## 服务端部署

### 开始之前

你需要准备：

1. **一台支持 Docker Compose 的 NAS**。下文以绿联 NAS 为例，群晖、威联通等只要支持 Docker Compose 也可参照调整路径。
2. **一个独立域名和 TLS 证书**，以及运行在 NAS 上的 Nginx（或其他反向代理）。时录服务端在容器内只监听 `127.0.0.1:18767`，对外必须通过 HTTPS 访问。
3. **服务端镜像**：`ghcr.io/你的小写用户名/chronometria:latest`（也提供 `sha-<提交哈希>` 标签用于固定版本）。

### 1. 取得镜像

建议镜像保持私有。到 GitHub 头像 → **Settings → Developer settings → Personal access tokens → Tokens (classic)**，新建一个设有有效期、且只勾选 `read:packages` 权限的令牌。然后在 NAS 的 SSH 终端登录镜像仓库（密码提示处粘贴令牌，**切勿把令牌写进 YAML**）：

```sh
sudo docker login ghcr.io -u 你的GitHub用户名
sudo docker pull ghcr.io/你的小写用户名/chronometria:latest
```

> 绿联图形界面可能使用独立的镜像仓库凭据。如果遇到 `unauthorized`，可以在图形界面中添加 ghcr.io 凭据，或者全程使用同一个 `sudo docker compose` 命令环境。

### 2. 准备目录与 Compose 配置

建议把项目库集中在一个专用的父目录中，例如 `/volume1/Archives`，管理员配置单独放在 `/volume1/docker/Chronometria/data`。**项目库目录必须事先存在。**

> 注意：如果你的项目库直接放在 `/volume1/LibraryA` 这类位置，那么父目录实际上是整个 `/volume1`，整卷挂载会让进程接触该用户可读写的全部内容。建议使用下文的逐库挂载方式，避免整卷授权。不要把 `docker` 目录列为项目库。

示例 `compose.yaml`（请替换其中的镜像用户名、路径、UID/GID 和库名）：

```yaml
services:
  chronometria:
    image: ghcr.io/yourname/chronometria:latest
    container_name: Chronometria
    restart: unless-stopped
    user: "1000:10"
    environment:
      LIBRARIES: "LibraryA"
    ports:
      - "127.0.0.1:18767:18767"
    volumes:
      - /volume1/docker/Chronometria/data:/data
      - type: bind
        source: /volume1/Archives
        target: /libraries
        bind:
          create_host_path: false
    read_only: true
    cap_drop: [ALL]
    security_opt: ["no-new-privileges:true"]
    networks: [chronometria]
networks:
  chronometria:
    name: chronometria_net
```

需要按实际情况修改：

- `image` 中的 `yourname`：镜像所属用户名（小写）；
- 父目录 `source`（示例为 `/volume1/Archives`）；
- `user` 中的 UID 和 GID（用 `id -u` 和 `id -g` 核实）；
- `LIBRARIES`：要开放的一级文件夹名，多个用英文逗号分隔，例如 `LibraryA,LibraryB`。名称不能包含逗号、路径分隔符或前后空格，只开放列出的库。

先创建好 `data` 目录，并给运行容器的普通账号授予 `data` 和所选项目库的读写权限。首次部署建议先用两个不含敏感内容的测试目录验证流程。

如果各项目库直接放在 `/volume1` 或分散在多个位置，保留 `/data` 挂载，把上面整个 `/libraries` 挂载项替换为逐库挂载，并把 `LIBRARIES` 设为对应名称：

```yaml
      - type: bind
        source: /volume1/LibraryA
        target: /libraries/LibraryA
        bind:
          create_host_path: false
      - type: bind
        source: /volume1/LibraryB
        target: /libraries/LibraryB
        bind:
          create_host_path: false
```

### 3. 启动服务端

**方式 A：在绿联 Docker 图形界面创建项目**

打开 **Docker → 项目 → 创建**，项目名填 `chronometria`，粘贴修改好的 `compose.yaml` 全文，然后创建并启动。

**方式 B：使用 SSH 命令行**

把修改好的 `compose.yaml` 放入 `/volume1/docker/Chronometria`，然后执行：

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

之后按[Mac 客户端使用](#mac-客户端使用)中的「连接时录服务端」配对工作区。

---

## 配置说明

`compose.yaml` 中主要配置项：

| 配置 | 说明 |
| --- | --- |
| `image` | 镜像地址，形如 `ghcr.io/你的小写用户名/chronometria:latest`，也可固定为 `sha-<提交哈希>` 标签 |
| `user` | 运行容器的 UID:GID，必须对 `data` 和所选项目库有读写权限 |
| `LIBRARIES` | 开放的顶级项目库目录名，英文逗号分隔；只开放列出的库 |
| `/data` 挂载 | 管理员账号、密钥、索引、同步基线和旧版本；必须与项目库分开，不能位于任何项目库内部 |
| `/libraries` 挂载 | 项目库所在父目录或逐库挂载；项目库目录必须预先存在 |
| `127.0.0.1:18767:18767` | 只监听本机回环地址，由 Nginx 反向代理对外提供 HTTPS |
| `read_only: true`、`cap_drop: [ALL]`、`no-new-privileges` | 容器最小权限加固 |

容器默认以多项目库模式启动（`/chronometria -libraries -root /libraries -state /data`）。

---

## 维护与安全

- **定期备份 `data` 目录和各个项目库中的 `Chronometria.txt`。** 另外也建议保留独立的文件快照；应用内旧版本目录不能代替备份。
- **不要重命名已绑定的项目库目录**：身份文件与服务端登记不一致时，容器会拒绝启动，而不是覆盖原文件。
- **不要把同一个库的身份文件复制给另一个库。** 初次启动只会在指定项目库中创建 `Chronometria.txt`，不会移动现有资料；如果目录里已有同名文件，请先核对并另行备份。
- **不要分享 `Chronometria.txt`**：服务端索引、下载和上传都会排除该保留文件名，但如果你通过其他同步工具分享整个目录，是否包含它取决于那个工具。
- **配对码泄露时**：先停止容器，把对应项目库的 `Chronometria.txt` 移到仅管理员可读、且不在项目库中的备份位置，再启动容器。该库会生成新的库 ID 和配对码，旧设备凭据失效，需要重新配对；其他库不受影响。
- **暂时关闭某个库**：从 `LIBRARIES` 中移除名称即可，重新加回后原有设备授权仍然保留。
- **只对外开放 HTTPS**，不要在公网暴露 `18767`，也不要将 `data` 目录挂载到项目库或通过其他工具分享。

**查看和撤销已配对设备：**

```sh
sudo docker exec Chronometria /chronometria -devices
sudo docker exec Chronometria /chronometria -revoke 设备ID
sudo docker exec Chronometria /chronometria -revoke all
```

设备列表从左到右依次为设备 ID、UTC 配对时间和所属库 ID。把 `设备ID` 替换为实际值；最后一条会撤销所有库的全部设备。

**更新服务端：**

拉取新版本镜像后，在同一个 Compose 项目目录执行：

```sh
sudo docker compose pull
sudo docker compose up -d
```
---

## 常见问题

**Q：没有 NAS 或不想部署服务端，能用吗？**
可以，直接使用 Mac 客户端的本地模式管理本地工作区；需要同步时再关联 NAS 或部署服务端。

**Q：会支持 Windows、Linux 或网页版吗？**
目前只开发了 macOS 客户端，其他平台暂未提供。客户端依赖本机文件夹的读写与版本管理，浏览器端受本地文件系统权限限制较大，后续是否推出其他平台版本请以更新说明为准。

**Q：忘记管理员密码怎么办？**
可以在 NAS 上重置单用户账号（会同时取消所有旧设备授权，设备需要重新配对）：

```sh
printf '至少14个字符的新密码\n' | sudo docker exec -i Chronometria /chronometria -account 新账号名
```

密码长度为 14 至 512 字节。

**Q：旧版客户端提示配对码十分钟有效？**
旧版设备需要重新配对。旧版客户端界面可能仍写着十分钟有效，但新服务端的库配对码是长期有效的，需要与管理员账号密码一起使用。不要使用旧版 `-invite` 命令。管理员可以配对各个库，而设备拿到的授权只对应单个库；此版本没有其他用户角色。

**Q：提示 `unauthorized` 或拉不到镜像？**
确认镜像名中的用户名已改为小写、已用带 `read:packages` 权限的令牌登录 `ghcr.io`，并且 NAS 图形界面与命令行使用同一套镜像仓库凭据。

**Q：容器启动报“身份文件与 data 不匹配”或“库不存在或是链接”？**
检查项目库目录是否真实存在而非符号链接、是否被重命名，以及该目录中的 `Chronometria.txt` 是否与 `data` 中登记的信息一致。请先备份，不要直接删除或覆盖。

**Q：同步时会不会删除本地或 NAS 的文件？**
不会。同步只新增或覆盖目标文件，不会因为另一端缺少文件而删除；源文件不存在时也会报错停止。需要删除文件时，请在确认目标状态后自行处理。

---
---

<a id="en"></a>

# Shilu · Chronometria

**Sync your files, safely, to your own NAS.**

Shilu (Chronometria) is a private cloud sync and document organization solution: the **Shilu 0.5** client on your Mac browses, organizes, compares, and transfers files, while the Chronometria server runs on your own NAS and stores your libraries, verifies identities, and keeps old versions. Your data always stays on your own devices and never passes through a third-party cloud service.

> **Platform note**: The client is currently available for macOS only (requires macOS 14 or later). Windows, Linux, and browser-based clients are not available yet. You can also use the client in local mode without a server.

---

## Contents

- [Features](#features)
- [How It Works](#how-it-works)
- [Using the macOS Client](#using-the-macos-client)
- [Server Deployment](#server-deployment)
- [Configuration Reference](#configuration-reference)
- [Maintenance and Security](#maintenance-and-security)
- [FAQ](#faq)

---

## Features

- **Works in local mode**: Without a server, the client can manage local workspaces on its own; you can associate a NAS later at any time.
- **Your data stays yours**: The server runs on your own NAS, and the client connects through an HTTPS domain you configure yourself.
- **Multiple libraries**: Each top-level folder under a parent directory on the NAS can be an independent library, and you can expose only some of them.
- **Per-library authorization**: Each library has its own identity file and long-term pairing code. After pairing, a device is authorized only for that library and cannot affect the others.
- **Compare first, then sync**: The client compares your local folder with the NAS first, and only writes after you select files and confirm the sync direction. Nothing changes silently in the background.
- **No silent deletion**: Sync only adds or overwrites files; it never deletes data on one side just because a file is missing on the other, and extra files on the target are not deleted either.
- **Backups before overwrite**: Before overwriting an existing file, the old version is saved in the server's `data` directory (and in the client's local versions directory) for recovery.
- **Full verification and atomic writes**: Files are verified with SHA-256, written to a temporary file first, and then moved into place, so an interrupted transfer never leaves a half-written file. If either side changes after comparison, the operation stops and asks you to compare again.
- **Single administrator, one-time registration**: A one-time setup code is generated on first launch, and the registration entry closes permanently once the administrator is registered.
- **Least-privilege container**: The container uses a read-only root filesystem, drops all Linux capabilities, and runs as an unprivileged user. The service port only listens on the local loopback address and is exposed through an HTTPS reverse proxy.

---

## How It Works

The system consists of three parts:

| Part | Location | Role |
| --- | --- | --- |
| Shilu 0.5 (macOS client) | Your Mac | Opens local workspaces, compares differences, confirms directions, and transfers files |
| Chronometria server | Docker container on the NAS | Provides library index, download, and upload APIs; manages the administrator account and device authorization |
| HTTPS reverse proxy (e.g. Nginx) | NAS or a container on the same host | Forwards HTTPS requests to the local Shilu server |

```text
Shilu 0.5 workspace on Mac
        │  ① Compare (index)  ② Upload / download (HTTPS + device credential)
        ▼
Nginx HTTPS reverse proxy
        │
        ▼
Chronometria container ──► /libraries/<library>   your archive files
        │
        └─────────────────► /data                  keys, account, index, old versions
```

**Key concepts:**

- **Library**: A top-level folder under `/libraries`, for example `/volume1/Archives/LibraryA`. On first launch, the server creates a reserved file named `Chronometria.txt` in the library root containing the library ID and a long-term pairing code. This file is excluded from indexing, downloads, and uploads, and should never be shared by other means.
- **Setup code**: Generated at `data/Setup.txt` on first launch. It is used only to register the first administrator and should be deleted after registration succeeds.
- **Pairing code**: One per library, valid long-term. Pairing requires the administrator account, password, and that library's pairing code together. After success, the device receives a device credential scoped only to that library.
- **Sync baseline**: The client stores the file fingerprints from the last successful sync for each workspace, so it can tell whether a file was "changed locally", "changed on NAS", or "changed on both sides" and give reliable sync suggestions.

> The Shilu 0.5 macOS client is distributed and installed separately and is not included in this repository. This repository contains the server, deployment configuration, and documentation.

---

## Using the macOS Client

### Installation and first launch

Install **Shilu 0.5** on your Mac (macOS 14 or later), then start by choosing **Add Workspace**. Each workspace corresponds to a local project folder.

In addition to sync, the client provides document browsing and preview, search, tag filtering, version organization, annotations, and notes. These features work in local mode as well.

### Mode 1: Local mode (no server required)

You can use the client to manage local files fully without deploying a NAS server:

1. Click **Add Workspace** and choose **Local Workspace**.
2. Select a folder on your Mac, or create a new local project folder.
3. You can then browse, filter, preview, and organize files in this workspace; files are stored only on this Mac.
4. If you want to sync later, you can associate a NAS in **Workspace Settings**.

If your NAS is already mounted in Finder, you can also associate the mounted NAS folder directly. This compares and syncs between two local folders and still does not require the Chronometria server.

Changes in local mode are not uploaded automatically. Deleting and overwriting are confirmed by you in the client, and the client also keeps the necessary local versions.

### Mode 2: Connect to the Chronometria server

Once the Chronometria server is deployed, follow these steps to create a networked workspace:

1. Complete the NAS setup and administrator registration as described in [Server Deployment](#server-deployment).
2. Open the target library root, for example `/volume1/Archives/LibraryA/Chronometria.txt`. The second line is the library ID, and the value after `Pairing code:` on the third line is the **long-term pairing code**. Copy only the characters after the colon, not the whole line. It is different from the setup code in `Setup.txt`.
3. Open **Shilu 0.5** → **Add Workspace** → select a local folder → choose **Shilu Server** → **Public · Nginx HTTPS**.
4. Enter the same HTTPS address (for example `https://chrono.example.com:8443`, without a path), the administrator account, password, and that library's pairing code. In the client UI, "entire NAS archive root" means the **single library** you just paired, not the whole NAS.
5. If you have multiple libraries, repeat for each library with a different local folder and pairing code. One local folder per library is recommended.

> Older client versions may still display "valid for 10 minutes" or "legacy LAN direct connection". Library pairing codes on the new server are long-term and must be used together with the administrator account and password. Old devices need to pair again; do not use the legacy `-invite` command.

### Compare and sync

- When you open a paired workspace or click **Compare Workspace Again**, the client scans the local folder and the corresponding NAS library and lists the comparison result for each file: **identical**, **local only**, **NAS only**, **changed locally**, **changed on NAS**, **changed on both sides**, **content differs**, **type conflict**, and so on.
- You select the files to sync and choose the direction (upload to NAS or download to local). Files that **changed on both sides or whose newer version cannot be determined are skipped by default** and need your review before proceeding.
- Transfers only start after confirmation. Before every transfer, the client verifies file fingerprints again. If either side changes after comparison, it stops and asks you to compare again.
- Directory structure is synced as well. If the two sides contain paths that differ only by letter case, symlinks, or file/directory type conflicts, the operation is rejected and you are asked to check.
- The maximum size of a single file is 32 GiB.
- Before overwriting a file, the old version is kept in `data/libraries/.../Versions/` on the server and in the client's local versions directory. This is an extra safety net, not a replacement for independent backups.
- Sync never deletes files: extra files on either the local side or the NAS are not deleted by the other side. If you need to delete files, confirm and handle them yourself.

---

## Server Deployment

### Before you begin

You will need:

1. **A NAS that supports Docker Compose**. The instructions below use a UGREEN NAS as an example; Synology, QNAP, and others can follow the same steps with adjusted paths.
2. **A dedicated domain name and TLS certificate**, plus Nginx (or another reverse proxy) running on the NAS. Inside the container, the Shilu server only listens on `127.0.0.1:18767` and must be accessed over HTTPS from outside.
3. **The server image**: `ghcr.io/your-lowercase-username/chronometria:latest` (a `sha-<commit>` tag is also published for pinning a version).

### 1. Get the image

We recommend keeping the image private. Go to your GitHub avatar → **Settings → Developer settings → Personal access tokens → Tokens (classic)**, and create a token with an expiration date and only the `read:packages` scope. Then log in to the registry from the NAS SSH terminal (paste the token at the password prompt; **never put the token in YAML**):

```sh
sudo docker login ghcr.io -u YOUR_GITHUB_USERNAME
sudo docker pull ghcr.io/your-lowercase-username/chronometria:latest
```

> The UGREEN web UI may use separate registry credentials. If you get `unauthorized`, add ghcr.io credentials in the web UI, or use the same `sudo docker compose` environment for everything.

### 2. Prepare directories and the Compose configuration

We recommend keeping your libraries under a dedicated parent directory such as `/volume1/Archives`, with administrator configuration stored separately at `/volume1/docker/Chronometria/data`. **Library directories must already exist.**

> Note: If your libraries are placed directly under `/volume1/LibraryA`, then the parent directory is actually the entire `/volume1`, and mounting the whole volume lets the process access everything that user can read and write. Use per-library mounts as shown below to avoid granting the whole volume. Do not list the `docker` directory as a library.

Example `compose.yaml` (replace the image username, paths, UID/GID, and library names):

```yaml
services:
  chronometria:
    image: ghcr.io/yourname/chronometria:latest
    container_name: Chronometria
    restart: unless-stopped
    user: "1000:10"
    environment:
      LIBRARIES: "LibraryA"
    ports:
      - "127.0.0.1:18767:18767"
    volumes:
      - /volume1/docker/Chronometria/data:/data
      - type: bind
        source: /volume1/Archives
        target: /libraries
        bind:
          create_host_path: false
    read_only: true
    cap_drop: [ALL]
    security_opt: ["no-new-privileges:true"]
    networks: [chronometria]
networks:
  chronometria:
    name: chronometria_net
```

Change these values as needed:

- `yourname` in `image`: the registry/username that owns the image (lowercase);
- the parent directory `source` (example: `/volume1/Archives`);
- the UID and GID in `user` (verify with `id -u` and `id -g`);
- `LIBRARIES`: the top-level folder names to expose, separated by English commas, for example `LibraryA,LibraryB`. Names cannot contain commas, path separators, or leading/trailing spaces. Only listed libraries are exposed.

Create the `data` directory first, and grant the unprivileged account running the container read and write access to `data` and the selected libraries. For the first deployment, we recommend testing with two directories that contain no sensitive data.

If your libraries live directly under `/volume1` or are scattered across multiple locations, keep the `/data` mount, replace the whole `/libraries` mount above with per-library mounts, and set `LIBRARIES` to the matching names:

```yaml
      - type: bind
        source: /volume1/LibraryA
        target: /libraries/LibraryA
        bind:
          create_host_path: false
      - type: bind
        source: /volume1/LibraryB
        target: /libraries/LibraryB
        bind:
          create_host_path: false
```

### 3. Start the server

**Option A: Create the project in the UGREEN Docker web UI**

Open **Docker → Projects → Create**, set the project name to `chronometria`, paste the edited `compose.yaml`, then create and start it.

**Option B: Use the SSH command line**

Place the edited `compose.yaml` in `/volume1/docker/Chronometria`, then run:

```sh
cd /volume1/docker/Chronometria
sudo docker compose pull
sudo docker compose up -d
sudo docker compose logs --tail 30
```

Use either the web UI or the command line. Non-existent directories and symlinks are rejected. To add or remove libraries later, update the Compose configuration and recreate the container.

### 4. Configure the HTTPS reverse proxy

See [`nginx.conf.example`](nginx.conf.example) in this repository and replace the domain, certificate paths, and port. Key points:

- Use a **dedicated domain** and reverse proxy the entire `/` path to the Shilu server, preserving the `Authorization` header, query parameters, and the `POST`, `GET`, and `PUT` methods. Old configurations that only forwarded `/v1` must also open the root path.
- Only expose the HTTPS port publicly; `18767` is a local-only plain HTTP port.
- For large uploads, raise the request body limit (the example uses `client_max_body_size 32g`), disable request/response buffering, and extend read/write timeouts.
- If Nginx uses host networking, the upstream address is `http://127.0.0.1:18767`.
- If Nginx is a bridged container on the same host, first run `sudo docker network connect chronometria_net YOUR_NGINX_CONTAINER`, then change the upstream to `http://chronometria:18767`. We recommend also adding this network to Nginx's own Compose file so it does not lose the connection after recreation.

### 5. Register the administrator

1. After startup, read the one-time setup code from `/volume1/docker/Chronometria/data/Setup.txt` on the NAS. This file should only be readable by the administrator.
2. Open `https://YOUR_DOMAIN:PORT/` in a browser and enter the setup code, administrator username, password (at least 14 characters), and confirmation.
3. Registration closes automatically once it succeeds. Delete `Setup.txt`. The web page only shows registration status; it does not provide file management or multi-user registration.

Then pair your workspace as described in [Using the macOS Client](#using-the-macos-client) → "Mode 2: Connect to the Chronometria server".

---

## Configuration Reference

Main configuration options in `compose.yaml`:

| Option | Description |
| --- | --- |
| `image` | Image address, such as `ghcr.io/your-lowercase-username/chronometria:latest`, or pinned to a `sha-<commit>` tag |
| `user` | UID:GID the container runs as; must have read/write access to `data` and the selected libraries |
| `LIBRARIES` | Top-level library folder names to expose, comma-separated; only listed libraries are exposed |
| `/data` mount | Administrator account, keys, index, sync baseline, and old versions; must be separate from libraries and not inside any library |
| `/libraries` mount | Parent directory of libraries or per-library mounts; library directories must already exist |
| `127.0.0.1:18767:18767` | Listens only on the local loopback address; exposed over HTTPS through the Nginx reverse proxy |
| `read_only: true`, `cap_drop: [ALL]`, `no-new-privileges` | Container least-privilege hardening |

The container starts in multi-library mode by default (`/chronometria -libraries -root /libraries -state /data`).

---

## Maintenance and Security

- **Back up the `data` directory and each library's `Chronometria.txt` regularly.** Independent file snapshots are also recommended; in-app version directories are not a replacement for backups.
- **Do not rename a bound library directory**: if the identity file does not match the server records, the container refuses to start instead of overwriting the original file.
- **Do not copy one library's identity file to another library.** On first launch, the server only creates `Chronometria.txt` in the specified libraries and does not move existing data. If a file with the same name already exists, verify it and back it up separately first.
- **Do not share `Chronometria.txt`**: the server excludes this reserved file from indexing, downloads, and uploads, but whether other sync tools include it when sharing the whole directory depends on those tools.
- **If a pairing code leaks**: stop the container, move that library's `Chronometria.txt` to a backup location readable only by the administrator and outside any library, then start the container again. The library gets a new ID and pairing code, old device credentials become invalid and require re-pairing, and other libraries are unaffected.
- **Temporarily disable a library**: remove its name from `LIBRARIES`. Existing device authorizations are kept when you add it back.
- **Expose only HTTPS publicly**, never expose `18767` to the internet, and do not mount the `data` directory inside a library or share it through other tools.

**List and revoke paired devices:**

```sh
sudo docker exec Chronometria /chronometria -devices
sudo docker exec Chronometria /chronometria -revoke DEVICE_ID
sudo docker exec Chronometria /chronometria -revoke all
```

The device list shows, from left to right, the device ID, UTC pairing time, and library ID. Replace `DEVICE_ID` with the actual value; the last command revokes all devices for all libraries.

**Update the server:**

After pulling the new image, run the following in the same Compose project directory:

```sh
sudo docker compose pull
sudo docker compose up -d
```

---

## FAQ

**Q: Can I use it without a NAS or without deploying a server?**
Yes. Use the Mac client in local mode to manage local workspaces; associate a NAS or deploy the server when you need sync.

**Q: Will Windows, Linux, or a web version be supported?**
Currently only the macOS client has been developed; other platforms are not available yet. The client relies on local folder read/write and version management; browsers have significant restrictions on local filesystem access. Please refer to release notes for any future platform support.

**Q: What if I forget the administrator password?**
You can reset the single-user account on the NAS (this also cancels all existing device authorizations, so devices must pair again):

```sh
printf 'A_PASSWORD_OF_AT_LEAST_14_CHARS\n' | sudo docker exec -i Chronometria /chronometria -account NEW_USERNAME
```

The password must be 14 to 512 bytes long.

**Q: An old client says the pairing code is valid for 10 minutes?**
Old devices need to pair again. Older client UIs may still say 10 minutes, but library pairing codes on the new server are long-term and must be used with the administrator account and password. Do not use the legacy `-invite` command. The administrator can pair all libraries, while each device's authorization covers only a single library; this version has no other user roles.

**Q: I get `unauthorized` or cannot pull the image?**
Make sure the username in the image name is lowercase, that you logged in to `ghcr.io` with a token that has `read:packages`, and that the NAS web UI and command line use the same registry credentials.

**Q: The container reports "identity file does not match data" or "library does not exist or is a symlink"?**
Check that the library directory actually exists (not a symlink), has not been renamed, and that its `Chronometria.txt` matches what is recorded in `data`. Back it up first; do not delete or overwrite it directly.

**Q: Will sync delete files on my Mac or NAS?**
No. Sync only adds or overwrites target files; it never deletes a file because it is missing on the other side, and it stops with an error if the source does not exist. If you need to delete files, confirm the target state and handle them yourself.

---

[Back to top / 返回顶部](#zh)
