<div align="center">
  <a href="https://github.com/CDDKL/biliTickerBuy-rs" target="_blank">
    <img width="160" src="assets/icon.ico" alt="logo">
  </a>
  <h2>biliTickerBuy-rs</h2>

<p>
  <!-- GitHub Release Version -->
  <a href="https://github.com/CDDKL/biliTickerBuy-rs/releases">
    <img src="https://img.shields.io/github/v/release/CDDKL/biliTickerBuy-rs" alt="GitHub release">
  </a>
  <!-- GitHub Downloads -->
  <a href="https://github.com/CDDKL/biliTickerBuy-rs/releases">
    <img src="https://img.shields.io/github/downloads/CDDKL/biliTickerBuy-rs/total" alt="GitHub downloads">
  </a>
  <!-- GitHub Issues -->
  <a href="https://github.com/CDDKL/biliTickerBuy-rs/issues">
    <img src="https://img.shields.io/github/issues/CDDKL/biliTickerBuy-rs" alt="GitHub issues">
  </a>
</p>

本仓库是基于上游仓库 [biliTickerBuy](https://github.com/mikumifa/biliTickerBuy) 改造的 Rust 版本：购票核心使用 Rust 重写，控制面板页面也使用 Vue 3 重新实现，相比上游版本显著降低了内存占用。

</div>

## ✨ 项目简介

- **Monorepo 结构**：`apps/` 放置可运行入口（`apps/server` 本地 API 服务、`apps/webui` 前端），`packages/bili-core` 整合全部可复用核心逻辑，`packages/bili-testkit` 提供测试辅助。
- **可扩展核心库**：`bili-core` 统一封装网络层、扫码登录与多账号管理、活动/票档查询与配置生成、抢票引擎与运行时、推送通知、代理池、校时、更新检查与本地自动更新；其他前端、机器人或自动化工具只需依赖 `bili-core` 一个 crate 即可复用全部能力（`bili_core::prelude` 提供常用类型快捷导入）。
- **Rust 后端**：`apps/server` 基于 `bili-core` 提供本地 API 与任务管理，支持准备/下单循环、限速与退避、代理分配、推送通知、校时、更新检查与本地自动更新（Web UI 点击“立即更新”即可下载并替换本地旧版本，保留所有配置并自动重启）。
- **内置 Web UI**：`apps/webui` 使用 Vue 3 + TypeScript + Nuxt UI（vite-plus 驱动），由 `btb-server` 在本地托管并代理 `/api`。
- **独立发布**：从 `v0.1.0` 开始由本仓库独立构建和发布 Windows、Linux、macOS 预编译包及 Docker 镜像。
- **历史与上游**：本项目基于上游 [mikumifa/biliTickerBuy](https://github.com/mikumifa/biliTickerBuy) 进行 Rust 化改造，保留完整的提交历史和原作者贡献。仓库保留 `upstream` 远程用于发现并同步上游的新功能与修复（默认禁止向 `upstream` 推送）。

## 🚀 快速开始

前往 [GitHub Releases](https://github.com/CDDKL/biliTickerBuy-rs/releases) 下载对应平台的压缩包：

| 平台 | 架构 | 下载包后缀 |
| --- | --- | --- |
| Windows | x86_64 | `windows-x86_64.zip` |
| Linux | x86_64 | `linux-x86_64.tar.gz` |
| Linux | aarch64 | `linux-aarch64.tar.gz` |
| macOS | Apple Silicon | `macos-aarch64.tar.gz` |
| macOS | Intel | `macos-x86_64.tar.gz` |

解压后运行启动脚本或直接执行 `btb-server`：

```bash
# Linux / macOS
./start.sh
# 或
./btb-server

# Windows
start.bat
# 或
btb-server.exe
```

启动后打开 <http://127.0.0.1:7860> 使用 Web UI。

常用环境变量：

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `BTB_BIND` | `127.0.0.1:7860` | HTTP 监听地址；设为 `0.0.0.0:7860` 可供其他设备访问 |
| `BTB_DATA_DIR` | 当前工作目录 | 保存 `cookies.json`、`config.json`、`tasks.json`、`configs/` 等数据 |
| `BTB_WEB_DIST` | 自动查找可执行文件旁的 `web/` | 指定 Web UI 静态资源目录 |
| `BTB_NTP_SERVERS` | 内置 NTP 列表 | 逗号分隔的 NTP 服务器；`none` 禁用 NTP |

完整安装方式（包括命令行安装脚本、Docker、macOS/Windows 提示）见 [安装指南](./docs/installation.md)。

## 🛠️ 从源码构建

前置要求：Node.js >= 22.18、pnpm（由 vite-plus / `vp` 管理）、Rust stable 工具链。

```bash
# 安装前端依赖并构建 Web UI
pnpm install --frozen-lockfile
pnpm run build

# 构建 Rust 二进制
pnpm run build:server

# 启动（服务会自动查找 apps/webui/dist，也可显式设置 BTB_WEB_DIST）
./target/release/btb-server
```

本地开发：

```bash
pnpm run dev          # Vite 开发服务器，/api 代理到 127.0.0.1:7860
pnpm run dev:server   # 本地 API + Web UI
```

测试与检查（全部开发命令统一由根目录 `package.json` 的 `scripts` 管理）：

```bash
pnpm run test:rust
pnpm run check
pnpm run test
pnpm run e2e     # 使用本机稳定版 Google Chrome，对 mock 服务运行浏览器端到端测试
pnpm run ready   # 完整检查、测试与构建
```

## 📚 文档

- [架构说明](./docs/architecture.md)：模块划分、数据流、打包与发布流程
- [安装指南](./docs/installation.md)
- [Docker 部署](./docs/docker-deployment.md)
- [代理 API 兼容说明](./docs/proxy-api-compatibility.md)
- [自建代理指南](./docs/proxy-self-hosting.md)
- [Rust 重写进度与测试映射](./docs/rust-rewrite.md)

## 🔄 同步上游

`upstream` 远程已配置为只读抓取（推送地址为 `no_push`），用于查看和合入上游变化：

```bash
git fetch upstream --tags --prune

# 查看上游已有但当前分支还没有的提交
git log --oneline --decorate main..upstream/main

# 将上游新功能/修复合入当前 main（保留完整作者信息与提交历史）
git merge upstream/main
```

> 也可以按需用 `git cherry-pick <commit>` 只挑选单个修复。

## ❗ 免责声明

本项目遵循 PolyForm Noncommercial License 1.0.0 许可协议，仅供个人学习与研究使用。未经作者书面授权，不得用于任何商业用途、商业服务、代抢服务或其他营利行为。严禁将本项目用于违法行为或违反相关平台规则的用途。由此产生的一切后果均由使用者自行承担，与作者无关。
若您 fork 或使用本项目，请务必遵守相关法律法规与目标平台规则。

本项目基于 [mikumifa/biliTickerBuy](https://github.com/mikumifa/biliTickerBuy) 进行 Rust 化改造，原始版权与许可声明保留在 [LICENSE](./LICENSE) 中。

## 🛡️ 平台尊重声明

本项目在设计时严格遵循「非侵入式」原则，避免对目标服务器（如 Bilibili）造成任何干扰。
如本项目中存在侵犯 Bilibili 公司合法权益的内容，请通过 issue 与本仓库维护者联系，我们将第一时间下架相关内容。感谢您的理解与包容。

## 🤩 项目贡献者

完整贡献历史见仓库提交记录与上游项目 [mikumifa/biliTickerBuy contributors](https://github.com/mikumifa/biliTickerBuy/graphs/contributors)。
