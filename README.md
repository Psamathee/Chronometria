# 时录 · Chronometria 2.0.0

Mac 上整理资料，NAS 上保存档案。时录提供本地浏览、文件标注、版本整理、两端比较和手动同步。新建工作区默认关闭自动改名。同步以所选方向的来源端为准。只有勾选目标端独有的条目并确认删除，才会移除对应的文件或空目录。

[Mac 客户端](#mac-客户端) · [NAS 部署](#nas-部署) · [配对与设备管理](#配对与设备管理) · [维护](#维护) · [开发与测试](#开发与测试) · [English](#english)

## Mac 客户端

适用于 macOS 14 及以上。解压匹配架构的客户端 ZIP，打开「时录·Chronometria」。本机构建默认采用临时签名，未公证。Mac 端的扫描、比较、传输、校验与备份均由 Swift 执行。

在「添加工作区」选择一个本地资料目录，按需要选择连接方式。

| 模式 | 适合的用法 | 需要准备 |
| --- | --- | --- |
| 仅本地 | 整理 Mac 上的资料 | 本地文件夹 |
| Finder 挂载目录 | 在 Mac 和已挂载的 NAS 目录之间手动同步 | 在 Finder 按 ⌘K 连接共享，再选对应目录 |
| 时录服务端 | 用独立域名访问 NAS 中的一个项目库 | HTTPS 地址和一次性配对码 |

两端文件夹应指向同一层级。工作区之间不得相互嵌套，也不要把应用数据目录放进工作区。网络工作区可选择整个已授权项目库或其中一个一级目录。选择一级目录后，服务端只遍历、校验和分页返回该目录下的内容。不同一级目录可以分别比较。设备仍获授权访问整座项目库，若要隔离设备的访问权限，请建立独立项目库。

### 日常使用

- 文件夹第一层作为项目。中栏可按分类、路径标签、手工标签、星标、关键词和两端差异筛选。右栏可预览、编辑标注或切换版本。标注只保存在本机。
- 「全部文件」「星标」「两端差异」平铺显示文件，并标明所属项目。点左侧项目名称即可浏览，只有项目内的子文件夹会收在中栏底部。点文件夹右侧的箭头展开，拖动上边缘的短横条调整高度。文件夹右侧的数字按材料计数，同一份材料的多个版本只计一次。
- 项目名右侧的 ↑ 以本地为准更新 NAS，↓ 以 NAS 为准更新本地。两者都先比较，只列出该项目的差异，忽略中栏筛选。默认勾选可执行项，包括目标端多出的文件和目录。可以取消勾选，替换和删除前还需核对。如果来源端整个项目不存在，删除项默认不勾选。
- 右键项目选择「删除项目…」，确认后将本地项目文件夹连同内容移入废纸篓，NAS 副本保留。项目只在 NAS 上时，可用右键菜单「核对 NAS 删除项…」逐项选择并确认。
- Word、Excel、PDF、PPT、图片、视频、音频、压缩和其他类型可以多选。直接选择类型会平铺列出各层匹配项，叠加「文件夹」可按目录浏览。单选「文件夹」只看当前层的文件夹及其内容。「全部类型」清除类型选择。
- ⌘R 刷新当前项目或全部本地文件。点击工作区的双箭头比较两端。可在齿轮菜单中选择「重新校验全部内容」，跳过指纹缓存。普通扫描还会检查设备号、文件编号、大小、修改时间和状态变更时间。两端在线比较确认某路径都已消失后，会清除该路径的共同基线。
- 在同步计划中选择方向，逐行勾选，或用「全选」勾选可执行的差异项。输入路径后「全选筛选结果」只添加当前匹配项，之前的勾选仍然有效。若只想处理筛选结果，请先「清空」。切换方向会重置为该方向的「推荐项」，默认跳过删除、双方均修改、没有共同基线的同名文件及本地已移走的项目。
- 先传输，再从最深层开始删除。删除或替换前会列出目标位置和路径供核对，文件先保留旧版本。只勾选文件夹不会递归删除其子项。即使勾选了父目录，只要还有隐藏或未选内容，就保留该目录。文件和目录同名冲突时，该路径和全部子项都要先手工整理。

| 同步方向 | 仅本地 | 仅 NAS | 两端内容不同 |
| --- | --- | --- | --- |
| 本地 → NAS | 在 NAS 新增 | 从 NAS 删除 | 用本地版本替换 NAS 版本 |
| NAS → 本地 | 从本地删除 | 在本地新增 | 用 NAS 版本替换本地版本 |

以上操作只对已勾选并确认的差异生效。若要让目标端与来源端一致，先清除路径筛选，再全选并核对删除清单。

- HTTPS 工作区需要反向代理放行 `DELETE /v3/file` 和 `POST /v3/absent`，保留 `Authorization`、`If-Match`、`If-None-Match` 和 `X-Chrono-*` 请求头。删除前会核对来源端缺失和目标端内容。离线缓存不能用于删除。
- 单独勾选深层文件时，时录会补齐缺少的父目录，已完成数量只计入勾选项。若所选 NAS 一级目录已被移走，时录会停止传输。请先检查挂载或重新选择工作区。
- 文件移动、改名和移到废纸篓只影响本地。自动版本整理会实际更改文件名，启用后按日期及同日 V 序号整理。依赖固定路径的文件请保持关闭。
- PDF 使用 PDFKit，其他文档可用 Quick Look。WPS、ET、DPS 的转换及部分预览需要单独安装 LibreOffice。请在清空废纸篓前核查转换结果。
- 单文件同步上限为 32 GiB。HTTPS 上传和下载均需为临时副本预留 Mac 磁盘空间。通过 SHA-256 校验后提交，目标已变化时停止替换。一个批次中已经成功写入的文件不会因后续失败自动回滚。
- 同步普通文件、目录和文件修改时间。隐藏项、Office 临时文件、系统保留路径、链接和库身份文件不参与服务端索引。请另行备份 Finder 扩展属性、ACL 和资源分叉。

## NAS 部署

服务端使用 Rust、Axum、Tokio 和 SQLite。Docker 支持 Linux ARM64 和 AMD64。建议在独立的测试库上完成一次上传、下载、冲突和恢复演练，再放入正式资料。

### 绿联 NAS 独立试跑

本地打包的 NAS 压缩包另附 `compose.ugreen.yaml`，单独使用这一个文件。它从包内源码构建，限制为两个编译任务，使用独立的容器名、网络和回环端口 18768，重启 NAS 后不会自动运行。

先解压到独立目录，例如 `/volume1/docker/Chronometria-test/build`。另建两个空目录 `/volume1/docker/Chronometria-test/data` 和 `/volume4/Chronometria-test/Trial`。核对卷号、挂载路径和运行用户 `1000:10` 的读写权限。在绿联 Docker 新建名为 `chronometria-test` 的项目，选择解压目录和这份配置，或在解压目录执行以下命令。

```sh
docker compose -p chronometria-test -f compose.ugreen.yaml config
docker compose -p chronometria-test -f compose.ugreen.yaml up -d --build
docker compose -p chronometria-test -f compose.ugreen.yaml logs --tail=30
curl -i http://127.0.0.1:18768/health
```

检查响应正文为 `ok`、协议为 `3` 且版本与包内 VERSION 一致。需要测试配对时，用独立的 HTTPS 测试域名反代至宿主机的 18768 端口，或让桥接反代加入 `chronometria_test_net` 后访问 `http://chronometria-test:18767`。只使用试跑目录下的 Setup.txt。结束时执行 `docker compose -p chronometria-test -f compose.ugreen.yaml down`，保留测试数据。下面各节是正式部署示例，路径和端口需另行核对。

### 1. 准备目录

示例采用绿联 NAS。建立以下目录，并为运行容器的 UID/GID 提供读写权限。项目库必须提前建立。

| NAS 路径 | 容器路径 | 内容 |
| --- | --- | --- |
| `/volume1/docker/Chronometria/data` | `/data` | 管理员、设备、库登记、数据库、旧版本 |
| `/volume1/Archives` | `/libraries` | 项目库父目录 |
| `/volume1/Archives/Uranometria` | `/libraries/Uranometria` | 第一个项目库 |
| `/volume1/Archives/冬夏` | `/libraries/冬夏` | 可选的第二个项目库 |

`/data` 请使用独立的 NAS 本机磁盘目录。不要把整个存储卷挂进容器。多个库分布在不同位置时，可在 Compose 中逐个绑定到 `/libraries/<库名>`。

### 2. 构建或拉取镜像

如果使用单独的 NAS 部署包，请在 NAS 解压后先编辑 `compose.yaml` 的路径、用户和项目库名单，再在解压目录内运行以下命令。它会使用本地源码构建，首次构建需要网络访问 Rust 基础镜像、Alpine 软件源和 crates.io。此模式下，后续 Compose 命令也要带上这两个文件。

```sh
docker compose -f compose.yaml -f compose.build.yaml up -d --build
docker compose -f compose.yaml -f compose.build.yaml logs --tail=30
curl -fsS http://127.0.0.1:18767/health
```

如果选择 GHCR，只需 [compose.yaml](compose.yaml)。请先确认对应版本的镜像已经发布，可见性为私有时先执行 `docker login ghcr.io`。不要把 GitHub 令牌写入 Compose。

按真实路径调整两个挂载源和 `user`。用 `id -u` 和 `id -g` 检查运行用户。用英文逗号分隔开放的项目库，例如 `LIBRARIES: "Uranometria,冬夏"`。只开放名单中的一级目录。

使用已发布镜像时，可在绿联 Docker 的「项目」粘贴调整后的 Compose，或在配置目录执行以下命令。

```sh
docker compose up -d
docker compose logs --tail=30
curl -fsS http://127.0.0.1:18767/health
```

健康检查应返回 `ok`，响应头包含 `X-Chrono-Protocol: 3` 和 `X-Chrono-Version`。可用 `curl -i http://127.0.0.1:18767/health` 检查。配对前，客户端会检查 HTTPS 地址下的 `/health`。若返回「未配对」或没有协议标记，请检查镜像及反向代理，客户端不会发送一次性配对码。容器以普通用户运行，根文件系统只读。若 NAS 修改了实际挂载点或权限，请先停服务检查配置。

### 3. 配置 HTTPS

参考 [nginx.conf.example](nginx.conf.example) 设置独立域名和受 Mac 信任的 TLS 证书。把整站转发到容器。宿主机只在 `127.0.0.1:18767` 发布明文 HTTP，公网只开放 HTTPS。不要直接把容器的端口暴露给公网。

同机桥接网络上的 Nginx 容器可加入 `chronometria_net`，使用 `http://chronometria:18767` 作为上游。保留原始请求方法、Authorization、If-Match、If-None-Match 和所有 `X-Chrono-*` 请求头，尤其是子目录上传用的 `X-Chrono-Folder`。关闭上传和下载缓冲，保持大文件请求体限制和较长超时。

管理页使用 Secure Cookie，请从 HTTPS 地址完成注册和登录。

## 配对与设备管理

1. 首次启动后在 NAS 的 `data/Setup.txt` 中读取初始化码。用浏览器访问自己的 HTTPS 域名，创建唯一管理员并设置至少 14 个字符的密码。注册后服务端关闭注册入口并尝试删除初始化文件。
2. 登录管理页，在要连接的库旁点击「生成配对码」。配对码有效期 10 分钟，只能使用一次。同一个库再次生成时，前一个尚未兑换的码立即失效，已经授权的设备不受影响。
3. 在 Mac 的「时录服务端」填入同一个 HTTPS 地址、设备名和配对码。点「配对并获取目录」，核对库名，选择整个库或一个一级目录，再比较两端。管理员密码不需要输入 Mac 客户端。
4. 设备凭据保存在 macOS 钥匙串。每个库分别配对。取消尚未完成的工作区设置时，若配对码已经兑换，可在管理页撤销不用的设备。
5. 在管理页查看设备、授权时间和所属库。撤销后该设备不能发起新的授权请求，已开始的下载不保证立即中断。管理会话 30 分钟后过期。在 Mac 工作区菜单也可以打开管理页。

NAS 管理员也可在终端查看和撤销设备，命令中的 ID 取自设备列表第一列。

```sh
docker exec Chronometria /chronometria devices
docker exec Chronometria /chronometria revoke DEVICE_ID
```

## 维护

- 首次启动会在各库根目录创建 `Chronometria.txt`，只含库名和随机 ID。不要删除、复制到其他库或手工修改。若登记与文件不匹配，服务端会拒绝启动。不要重命名已绑定的库。
- 时录 2.0.0 和渡口 2.0.0 只使用 v3 协议。先暂停所有同步，再同时更新服务端和所用客户端。保留原来的 `/data`、`/libraries`、`LIBRARIES`、用户和权限。设备授权与各库索引分别保存在 `/data/accounts.sqlite3` 和 `/data/libraries/<ID>/index.sqlite3`。不要用部署示例覆盖已有挂载。
- 服务端已取消后台轮询和定时目录遍历。空闲时，文件监听只在内存中合并变化路径。收到文件变化通知本身不会触发时录打开索引库、遍历资料目录或计算文件哈希。上传、覆盖和删除成功后也会记录对应路径。
- 客户端主动比较或同步前核对时，服务端根据需要刷新索引。距离上次目录复核不足 15 分钟且监听可靠时，优先检查变动路径及其子树，没有变动就复用现有索引。满 15 分钟只表示下次请求需要核对文件属性，时间到达时不会自动读盘。连续翻页沿用同一份快照。
- 重启后首次比较、待处理路径超过 4,096 条或发现监听异常时，会在客户端发起请求后核对目录属性，复用未变化文件的 SHA-256。监听不可用时每次比较都复核。若文件系统静默漏报，外部变动可能到下次复核才显示，点「全量校验」可立即重读所选范围的全部文件。
- 启动容器、登记文件监听、用户请求和传输操作仍可能访问硬盘。其他容器或 NAS 自身的任务也可能影响休眠。
- 渡口通过 `POST /v3/index` 显示实时进度。每页均返回 `application/x-ndjson`，扫描时约每 200 毫秒推送最新计数。每页只有最后一行包含清单，翻页时必须匹配快照编号。扫描失败、流中断或清单不完整时停止本次核对。代理需保留 Content-Type 并关闭响应缓冲，Nginx 示例已包含 `proxy_buffering off`。
- 服务器被替换或删除的文件保存在 `/data/libraries/<ID>/Versions/`。客户端设置和本地旧版本保存在 `~/Library/Application Support/Chronometria/`，其中 `Pairs/<标识>/Local/Versions/` 保存本地旧文件，`NAS/Versions/` 保存 Finder 挂载模式下的目标旧文件。旧版本不会自动清理。
- 备份时先停止服务，再将整个 `data` 和对应的各个项目库一起做快照或复制，保留库身份文件及 SQLite 相关文件。恢复前先在独立位置核对。历史版本不能替代独立备份。
- 升级镜像前先做备份。保留原有数据目录、项目库和挂载路径。GHCR 固定版本需修改镜像标签，使用 `latest` 可保留原配置。新镜像发布后执行 `docker compose pull` 和 `docker compose up -d`。本地构建时重新运行构建命令后重建容器。
- 首次部署请使用空白的服务端状态目录。启动时会核对已选库，若检测到其他账号文件、孤立的 `Setup.txt` 或库身份不匹配，会在生成初始化码和登记新库前停止。请先核对挂载并备份资料。

## 开发与测试

Swift 客户端采用 Swift 6 语言模式，需要支持 Swift Testing 的 Swift 6 工具链。客户端构建与服务端构建相互独立。

```sh
swift test
./scripts/release.sh
```

在完整工程内运行 `./scripts/bundles.sh`，可另行打包完整源码和 NAS 部署文件。应用、压缩包及校验文件输出到 `release/`。版本来自 `VERSION`。脚本会复验解压后的代码签名，不自动公证、安装或发布。可通过 `CHRONOMETRIA_SIGN_IDENTITY` 指定签名身份。

Rust 端使用稳定版工具链、C 编译器和随 rusqlite 构建的 SQLite。测试均使用临时目录。最后一项需要本机允许监听回环端口。

```sh
cd Server
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked
python3 ../scripts/check-server.py target/debug/chronometria
```

GitHub Actions 在测试通过后，仅从 main 分支构建并发布双架构服务端镜像。Docker 构建上下文只包含 Rust 项目。Swift 源码、客户端发布包和本机数据不进入镜像。

## English

Chronometria 2.0.0 combines a native SwiftUI macOS client with a Rust NAS service. Both desktop clients and the service use protocol v3. Update them together. The client checks for HTTP 200, `ok` and `X-Chrono-Protocol: 3` at `/health` before sending an invitation. Every `POST /v3/index` page is an NDJSON stream. Porthmos shows live progress during the scan. Only a complete final page with a matching revision can be used for sync.

1. Prepare a dedicated state directory and a parent folder containing the libraries. Edit the bind mounts, UID/GID, and the comma-separated `LIBRARIES` list in [compose.yaml](compose.yaml).
2. Build from source with `docker compose -f compose.yaml -f compose.build.yaml up -d --build`. For an already published GHCR image, use `docker compose up -d` instead. Check `/health`.
3. Put the whole site behind HTTPS using [nginx.conf.example](nginx.conf.example). Keep port 18767 private. Register the administrator with the one-time code in `data/Setup.txt`.
4. Generate a single-use, ten-minute invitation for one library in the web dashboard. Enter the HTTPS origin, device name and invitation in the Mac app. The device token is stored in Keychain. Revoke unused devices from the dashboard.
5. Choose the source and review the checked paths. Local → NAS changes the NAS. NAS → Local changes the Mac. Select All adds visible differences, including deletions. Clear the selection first to exclude hidden matches. Switching direction resets the selection to recommendations, which exclude deletions.
6. Confirm the target and the list of files to replace or remove. Files are verified with SHA-256 and backed up under `Versions` before replacement or deletion. Only checked, empty directories are removed. The single-file limit is 32 GiB. Back up the complete state and libraries together while the service is stopped.

All Files, Favorites and Differences show a flat list with project names. Click a project to see its subfolders in nested drawers. Select Folder alongside a file type to keep the drawers while filtering. Click a drawer arrow to expand it and drag its top handle to resize it.

Use ↑ beside a project to update the NAS from the Mac, or ↓ to update the Mac from the NAS. The plan covers that project regardless of the current file filters. It preselects all eligible changes, including deletions, unless the entire source project is missing. Review replacements and deletions before confirming. Right-click a project to move its local folder to the Trash and keep its NAS copy. For a NAS-only project, the context menu opens a checklist with deletions initially unchecked.

Forward `DELETE /v3/file` and `POST /v3/absent` with their conditional headers. Preserve the state and library mounts when updating the service.

The Rust service keeps per-library SQLite indexes. It coalesces change notifications in memory without polling the index or scheduling background scans. The next comparison or preflight checks affected paths. Once the last metadata audit is 15 minutes old, the next request checks the entire selected scope. Expiry alone does not trigger disk access. Restarting the service or losing file notifications also requires an on-demand audit. Startup, watcher registration and client requests may still access the disks. Unchanged content hashes are reused. External edits on filesystems that silently miss events can take until the next audit to appear. Use a full verification to force a reread. Proxies should forward Accept and Content-Type and disable response buffering for live progress. Selecting a top-level folder restricts the scan and transfer to its descendants. The device still has access to the whole library. If the selected folder disappears, uploads stop. Keep all `X-Chrono-*` headers intact at the reverse proxy. Run `swift test` and `./scripts/release.sh` for the Mac app. Run `cargo test --locked` in `Server` for the service.
