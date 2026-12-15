# Docker 部署指南

本文说明如何使用 GitHub Container Registry 中基于上游项目 [mikumifa/biliTickerBuy](https://github.com/mikumifa/biliTickerBuy) 进行 Rust 化改造的 `biliTickerBuy-rs` 镜像部署服务。

当前镜像地址：

- GitHub Packages：`https://github.com/CDDKL/biliTickerBuy-rs/pkgs/container/bilitickerbuy-rs`
- GHCR 镜像名：`ghcr.io/cddkl/bilitickerbuy-rs`

镜像内置 `btb-server`、`btb` 与构建好的 Web UI 静态资源，默认监听 `0.0.0.0:7860`，数据目录为 `/data`。

## 前置要求

- Docker Engine 或 Docker Desktop
- 如使用 `docker compose`，需要安装 Docker Compose

## 方式一：使用 docker run

### 最小启动

```bash
docker run -d \
  --name bilitickerbuy \
  -p 7860:7860 \
  -v $(pwd)/data:/data \
  ghcr.io/cddkl/bilitickerbuy-rs:latest
```

启动后访问：

```text
http://服务器IP:7860
```

### 带持久化挂载启动

上面的 `/data` 挂载已经持久化了 `cookies.json`、`config.json`、`tasks.json` 和 `configs/`。查看日志：

```bash
docker logs -f bilitickerbuy
```

停止并删除容器：

```bash
docker rm -f bilitickerbuy
```

## 方式二：使用 docker compose

仓库根目录的 `docker-compose.yml` 已按 Rust 版本配置：

```yaml
services:
  bilitickerbuy:
    build: .
    image: ghcr.io/cddkl/bilitickerbuy-rs:latest
    container_name: bilitickerbuy
    ports:
      - "7860:7860"
    environment:
      - BTB_BIND=0.0.0.0:7860
      - BTB_DATA_DIR=/data
    volumes:
      - ./data:/data
    restart: unless-stopped
```

本地构建并启动：

```bash
docker compose up -d --build
```

使用已发布镜像（不本地构建）时，可以先 `docker compose pull` 再启动，或直接使用 `docker run` 方式一。

查看日志：

```bash
docker compose logs -f
```

停止：

```bash
docker compose down
```

## 常用环境变量

| 环境变量 | 默认值（镜像内） | 说明 |
| --- | --- | --- |
| `BTB_BIND` | `0.0.0.0:7860` | HTTP 监听地址 |
| `BTB_DATA_DIR` | `/data` | 数据目录 |
| `BTB_WEB_DIST` | `/app/web` | Web UI 静态资源目录 |
| `BTB_NTP_SERVERS` | 内置列表 | 逗号分隔的 NTP 服务器；`none` 禁用 NTP |
| `BTB_RELEASES_URL` | 本仓库 GitHub Releases API | 更新检查使用的 Releases 接口 |

## 更新镜像

```bash
docker pull ghcr.io/cddkl/bilitickerbuy-rs:latest
docker rm -f bilitickerbuy
docker run -d \
  --name bilitickerbuy \
  -p 7860:7860 \
  -v $(pwd)/data:/data \
  ghcr.io/cddkl/bilitickerbuy-rs:latest
```

如果使用固定版本，将 `latest` 替换为目标版本标签，例如：

```bash
ghcr.io/cddkl/bilitickerbuy-rs:v0.2.0
```

使用 `docker compose` 时，修改镜像标签后执行：

```bash
docker compose pull
docker compose up -d
```

## 常见问题

### 无法访问页面

优先检查：

- 容器是否正常运行：`docker ps`
- 日志中是否有报错：`docker logs -f bilitickerbuy`
- 宿主机防火墙是否放行了 `7860`
- 云服务器安全组是否放行了 `7860`

### 配置和登录状态丢失

确保挂载了 `/data`，例如 `-v $(pwd)/data:/data`。否则删除容器后数据会一起丢失。

### 查看可用标签

GitHub Packages 页面：

`https://github.com/CDDKL/biliTickerBuy-rs/pkgs/container/bilitickerbuy-rs`
