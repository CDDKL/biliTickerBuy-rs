# 安装指南

本文档适用于基于上游项目 [mikumifa/biliTickerBuy](https://github.com/mikumifa/biliTickerBuy) 进行 Rust 化改造的 `biliTickerBuy-rs`（由本仓库独立发布）。当前版本为 `v0.3.0`。

## 系统要求

| 平台 | 支持情况 | 说明 |
| --- | --- | --- |
| Windows | 支持 | Windows 10 或更高版本，x86_64 |
| Linux | 支持 | x86_64 / aarch64，预构建版本要求 glibc 2.35（Ubuntu 22.04 或更高版本） |
| macOS | 支持 | Apple Silicon 与 Intel |
| Docker | 支持 | Linux amd64 镜像 |
| 源码构建 | 支持 | Rust stable + Node.js >= 22.18 + pnpm / `vp` |

## 发布包说明

每个平台的压缩包都包含以下内容：

```text
biliTickerBuy-<version>-<platform>/
├── btb-server        # Web 服务与本地 API（Windows 为 btb-server.exe）
├── btb               # 命令行工具（Windows 为 btb.exe）
├── web/              # 构建好的 Web UI 静态资源
├── start.sh          # Linux / macOS 启动脚本
├── start.bat         # Windows 启动脚本
├── README.md
└── LICENSE
```

`btb-server` 默认从 `127.0.0.1:7860` 起尝试监听；如果端口已被其他程序占用，会自动向后顺延到 `7861`、`7862` 等空闲端口，并以实际输出的地址为准。它会自动查找可执行文件同级的 `web/` 目录提供前端页面。数据文件（`cookies.json`、`config.json`、`tasks.json`、`configs/`）默认写入启动时的当前工作目录。

## 方法一：下载预构建版本

前往 [GitHub Releases](https://github.com/CDDKL/biliTickerBuy-rs/releases)，下载与当前系统及处理器架构对应的压缩包：

| 系统 | 处理器架构 | 安装包标识 | 文件后缀 |
| --- | --- | --- | --- |
| Windows | x86_64 / AMD64 | `windows-x86_64` | `.zip` |
| Linux | x86_64 / AMD64 | `linux-x86_64` | `.tar.gz` |
| Linux | ARM64 / AArch64 | `linux-aarch64` | `.tar.gz` |
| macOS | Apple Silicon | `macos-aarch64` | `.tar.gz` |
| macOS | Intel | `macos-x86_64` | `.tar.gz` |

例如在 Linux x86_64 上下载 `biliTickerBuy-v0.3.0-linux-x86_64.tar.gz`：

```bash
tar -xzf biliTickerBuy-v0.3.0-linux-x86_64.tar.gz
cd biliTickerBuy-v0.3.0-linux-x86_64
./start.sh
```

Windows 解压 `biliTickerBuy-v0.3.0-windows-x86_64.zip` 后双击 `start.bat`，或在 PowerShell 中运行：

```powershell
.\btb-server.exe
```

启动后访问：

```text
http://127.0.0.1:7860
```

> 如果希望通过其他设备访问，请设置监听地址：
>
> ```bash
> BTB_BIND=0.0.0.0:7860 ./start.sh
> ```
>
> 并确保宿主机防火墙放行 `7860` 端口。

### macOS 提示

首次运行如果被 Gatekeeper 拦截，可移除下载隔离属性：

```bash
xattr -dr com.apple.quarantine biliTickerBuy-v0.3.0-macos-aarch64
```

### macOS 双击启动（.app）

在 macOS 上可以把程序打包成 `.app` 应用，双击即可启动本地服务并打开浏览器，不需要打开终端。在仓库根目录执行：

```bash
# --build 会先构建 Web UI 与 Rust release 二进制；已有构建产物时可省略
assets/macos/package-macos-app.sh --build
```

脚本默认把应用安装到 `/Applications/biliTickerBuy.app`（目录不可写时回退到 `~/Applications/biliTickerBuy.app`），也可以用 `--dest <路径>` 指定安装位置。

- 运行时数据固定使用 `~/.local/share/biliTickerBuy`，已有的 `config.json`、`cookies.json`、`tasks.json`、`configs/` 会直接复用，不会被覆盖。
- 应用本身是原生 macOS 程序：启动后在 Dock 显示应用图标，并在菜单栏显示状态图标；点击 Dock 图标或菜单栏图标中的“打开管理页面”会重新打开 Web UI。
- 启动时会通过 `Contents/Resources/app-launcher.sh` 在后台启动 `Contents/Resources/btb-server`，从 `127.0.0.1:7860` 起检测端口，若被其他应用占用则自动向后顺延到空闲端口，自动打开对应地址的浏览器页面，不会抢占已有应用的端口。
- 重复双击会先检测已运行的本应用实例（记录在 `~/Library/Logs/biliTickerBuy/server.port`，并通过系统监听端口列表检查 7860 起的端口范围），只打开浏览器页面，不会重复启动；仅识别带有 `biliTickerBuy` 健康标识的实例，不会误连其他占用 7860 的程序。
- 日志写入 `~/Library/Logs/biliTickerBuy/server.log` 和 `~/Library/Logs/biliTickerBuy/launcher.log`，服务 PID 记录在 `~/Library/Logs/biliTickerBuy/server.pid`。
- 关闭浏览器页面不会停止后台服务；通过菜单栏或应用菜单退出（`⌘Q`）会同时停止由本次启动创建的服务。也可以用 `kill "$(cat ~/Library/Logs/biliTickerBuy/server.pid)"` 手动停止。
- 应用包含当前架构的二进制（Apple Silicon 上为 arm64）。本地构建的 `.app` 没有下载隔离属性；如果复制到其他机器后被 Gatekeeper 拦截，可执行 `xattr -dr com.apple.quarantine /Applications/biliTickerBuy.app`。

### Windows 提示

如果 Windows Defender 或 SmartScreen 弹出提示，请先确认压缩包来自本项目的官方 GitHub 仓库：

[GitHub Releases](https://github.com/CDDKL/biliTickerBuy-rs/releases)

确认来源可信后选择继续运行即可。

## 方法二：Linux / macOS 命令行安装

安装脚本会自动识别当前系统和处理器架构、下载最新版本的压缩包，并创建 `btb` 启动命令。

```bash
curl -fsSL https://raw.githubusercontent.com/CDDKL/biliTickerBuy-rs/main/install.sh | sh
```

安装完成后运行：

```bash
btb
```

然后访问 <http://127.0.0.1:7860>。

安装脚本支持以下环境变量：

| 环境变量 | 说明 |
| --- | --- |
| `GH_PROXY` | GitHub 下载加速前缀，设为空可禁用代理 |
| `VERSION` | 指定要安装的版本标签，例如 `v0.3.0`，默认安装最新正式版 |
| `INSTALL_DIR` | 程序安装目录，默认 `$HOME/.local/share/biliTickerBuy` |
| `BIN_DIR` | `btb` 启动命令所在目录，默认 `$HOME/.local/bin` |

示例：禁用代理直连 GitHub 安装指定版本：

```bash
curl -fsSL https://raw.githubusercontent.com/CDDKL/biliTickerBuy-rs/main/install.sh |
  GH_PROXY="" VERSION="v0.3.0" sh
```

安装脚本默认使用 `https://gh-proxy.org` 作为下载加速前缀；如果失效可以设置 `GH_PROXY=""` 直连，或在 [ghproxy.link](https://ghproxy.link/) 查找其他可用前缀。

## 方法三：使用 Docker

Docker 镜像由 GitHub Container Registry 提供：

```bash
docker run -d \
  --name bilitickerbuy \
  -p 7860:7860 \
  -v $(pwd)/data:/data \
  ghcr.io/cddkl/bilitickerbuy-rs:latest
```

启动后访问 `http://127.0.0.1:7860`。完整说明（含 `docker compose`、数据持久化、升级与常见问题）见 [Docker 部署指南](./docker-deployment.md)。

## 方法四：从源码构建

前置要求：

- Rust stable 工具链
- Node.js >= 22.18
- pnpm（项目通过 `vp` / vite-plus 管理前端依赖与构建）

```bash
# 安装依赖并构建 Web UI
vp install
vp run webui#build

# 构建 Rust 二进制
cargo build --release --locked -p btb-server -p btb-cli

# 运行（默认会自动查找 apps/webui/dist，也可以显式指定）
./target/release/btb-server
# 或
BTB_WEB_DIST=apps/webui/dist ./target/release/btb-server
```

## 常用环境变量

| 环境变量 | 默认值 | 说明 |
| --- | --- | --- |
| `BTB_BIND` | `127.0.0.1:7860` | HTTP 服务起始监听地址；端口被占用时自动向后顺延 |
| `BTB_DATA_DIR` | 当前工作目录 | 数据目录（Cookies、配置、任务、`configs/`） |
| `BTB_WEB_DIST` | 自动查找 `web/` 或 `apps/webui/dist` | Web UI 静态资源目录 |
| `BTB_NTP_SERVERS` | 内置列表 | 逗号分隔的 NTP 服务器；设为 `none` 可禁用 NTP |
| `BTB_RELEASES_URL` | 本仓库 GitHub Releases API | “检查更新”使用的 Releases 接口 |
| `BTB_SHOW_BASE` / `BTB_PASSPORT_BASE` / `BTB_API_BASE` / `BTB_MALL_BASE` | 官方地址 | 覆盖 Bilibili 相关接口地址（主要用于测试或代理） |
| `BTB_NOTIFY_BASE` | 官方地址 | 覆盖通知渠道请求基地址（主要用于测试） |

## 更新与卸载

### 自动更新（本地安装版本）

使用 `install.sh`、发布压缩包或 macOS `.app` 安装的本地版本，可以在 Web UI 的“检查更新”页面选择更新通道并点击“检查”，发现新版本后点击“立即更新”：

1. 服务端按当前系统和架构选择对应的 GitHub Release 安装包并下载到安装目录内的临时目录。
2. 使用同一发布中的 `SHA256SUMS.txt` 校验安装包 SHA-256，并只解压出程序包内容。
3. 仅替换安装目录中的程序文件（`btb-server`、`btb`、`web/`、`start.sh`/`start.bat`、`README.md`、`LICENSE`），**不会触碰** `config.json`、`cookies.json`、`cookies.json.bak`、`tasks.json`、`configs/` 或安装目录中的其他文件；即使数据目录与安装目录相同，配置也会保持不变。macOS `.app` 会在替换后自动重新进行本地签名。
4. 服务会自动以相同监听地址重启加载新版本，页面在检测到新版本后自动刷新。若有任务正在运行或排队，更新会被拒绝，请先停止任务。

自动更新需要当前用户对安装目录具有写入权限，并能访问 GitHub；Docker 容器或源码构建（`cargo run` / 未按发布包布局运行）不支持自动更新，接口会返回提示，请使用手动更新或重新拉取镜像。

### 手动更新

前往 [GitHub Releases](https://github.com/CDDKL/biliTickerBuy-rs/releases) 下载新版本压缩包，停止旧进程后覆盖解压到新的目录即可。数据文件位于 `BTB_DATA_DIR`（默认当前工作目录）或 Docker 的 `/data`，不会随程序包更新而丢失。

Web UI 的“检查更新”页面会读取本仓库的 Release 列表。

### 卸载

- 手动安装：删除解压目录及数据目录。
- `install.sh` 安装：删除 `INSTALL_DIR`、`BIN_DIR/btb`，并清理 shell 配置中的 PATH 标记块（`# >>> biliTickerBuy PATH >>>` 到 `# <<< biliTickerBuy PATH <<<`）。
- Docker：`docker rm -f bilitickerbuy`，并删除挂载的数据目录。

## 常见问题

### 下载失败

如果命令行安装脚本下载失败，可以：

1. 检查当前网络是否能够访问 GitHub。
2. 更换 `GH_PROXY` 加速前缀。
3. 设置 `GH_PROXY=""` 禁用代理并重试。
4. 手动前往 [GitHub Releases](https://github.com/CDDKL/biliTickerBuy-rs/releases) 下载。

### 打不开 Web 页面

1. 确认 `btb-server` 正在运行，终端应输出 `btb-server listening on http://127.0.0.1:<实际端口>`；如果 7860 被占用，请使用输出中顺延后的实际端口。
2. 确认压缩包内的 `web/index.html` 存在；如果手动移动了二进制，需要保留同级的 `web/` 目录，或设置 `BTB_WEB_DIST`。
3. 如果通过局域网访问，确认使用 `BTB_BIND=0.0.0.0:7860` 启动并放行防火墙端口。

### Linux / macOS 安装后找不到 `btb`

安装脚本会将 `BIN_DIR` 加入 `PATH`。更新后的 `PATH` 通常不会立即作用于已打开的终端，请关闭并重新打开终端后重试，或使用安装完成时提示的完整路径。
