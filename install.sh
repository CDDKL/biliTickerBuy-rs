#!/usr/bin/env sh
set -eu

# Installs a prebuilt biliTickerBuy Rust release on Linux or macOS and creates
# a `btb` launcher that starts the bundled btb-server Web UI.
REPO="CDDKL/biliTickerBuy-rs"
UNAME_S="$(uname -s)"
UNAME_M="$(uname -m)"

# Optional GitHub download proxy prefix. Set GH_PROXY="" to disable.
GH_PROXY="${GH_PROXY-https://gh-proxy.org}"

INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/share/biliTickerBuy}"
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
LAUNCHER_PATH="$BIN_DIR/btb"

PATH_MARKER_BEGIN="# >>> biliTickerBuy PATH >>>"
PATH_MARKER_END="# <<< biliTickerBuy PATH <<<"

case "$UNAME_S:$UNAME_M" in
  Linux:x86_64|Linux:amd64)
    PLATFORM_KEY="linux-x86_64"
    ;;
  Linux:aarch64|Linux:arm64)
    PLATFORM_KEY="linux-aarch64"
    ;;
  Darwin:arm64|Darwin:aarch64)
    PLATFORM_KEY="macos-aarch64"
    ;;
  Darwin:x86_64|Darwin:amd64)
    PLATFORM_KEY="macos-x86_64"
    ;;
  *)
    echo "当前平台暂不支持该安装脚本：$UNAME_S/$UNAME_M" >&2
    exit 1
    ;;
esac

require_cmd() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "缺少必要命令：$1" >&2
    exit 1
  }
}

# Prefixes a GitHub URL with GH_PROXY when a proxy is configured.
resolve_url() {
  original_url="$1"
  case "${GH_PROXY:-}" in
    "")
      printf '%s\n' "$original_url"
      ;;
    */)
      printf '%s%s\n' "$GH_PROXY" "$original_url"
      ;;
    *)
      printf '%s/%s\n' "$GH_PROXY" "$original_url"
      ;;
  esac
}

# Fetches a URL to stdout or to a file using curl or wget.
http_get() {
  url="$1"
  output="${2:-}"

  if command -v curl >/dev/null 2>&1; then
    if [ -n "$output" ]; then
      rm -f "${output}.part"
      if curl --fail --location --silent --show-error \
        --connect-timeout 15 --retry 2 \
        --header 'Accept: application/octet-stream' \
        --header 'User-Agent: biliTickerBuy-installer' \
        --output "${output}.part" "$url"; then
        mv -f "${output}.part" "$output"
        return 0
      fi
      rm -f "${output}.part"
      return 1
    fi
    curl --fail --location --silent --show-error \
      --connect-timeout 15 --retry 2 \
      --header 'Accept: application/json' \
      --header 'User-Agent: biliTickerBuy-installer' \
      "$url"
    return $?
  fi

  if command -v wget >/dev/null 2>&1; then
    if [ -n "$output" ]; then
      rm -f "${output}.part"
      if wget --output-document="${output}.part" --quiet \
        --timeout=15 --tries=2 \
        --header='Accept: application/octet-stream' \
        --header='User-Agent: biliTickerBuy-installer' \
        "$url"; then
        mv -f "${output}.part" "$output"
        return 0
      fi
      rm -f "${output}.part"
      return 1
    fi
    wget --quiet --output-document=- \
      --timeout=15 --tries=2 \
      --header='Accept: application/json' \
      --header='User-Agent: biliTickerBuy-installer' \
      "$url"
    return $?
  fi

  echo "缺少必要命令：curl 或 wget" >&2
  return 1
}

# Downloads a URL, retrying through GH_PROXY if the direct request fails.
download_with_fallback() {
  url="$1"
  output="$2"
  if http_get "$url" "$output" 2>/dev/null; then
    return 0
  fi
  proxy_url="$(resolve_url "$url")"
  if [ -n "${GH_PROXY:-}" ] && [ "$proxy_url" != "$url" ]; then
    echo "[biliTickerBuy] 直连失败，正在尝试通过代理下载..." >&2
    if http_get "$proxy_url" "$output"; then
      return 0
    fi
  fi
  return 1
}

# Resolves the latest published release tag from the GitHub Releases API.
resolve_latest_version() {
  api_url="https://api.github.com/repos/$REPO/releases/latest"
  json=""
  if json="$(http_get "$api_url" 2>/dev/null)"; then
    :
  else
    proxy_url="$(resolve_url "$api_url")"
    if [ -n "${GH_PROXY:-}" ] && [ "$proxy_url" != "$api_url" ]; then
      if ! json="$(http_get "$proxy_url")"; then
        echo "获取最新版本失败：$api_url" >&2
        return 1
      fi
    else
      echo "获取最新版本失败：$api_url" >&2
      return 1
    fi
  fi
  tag="$(printf '%s\n' "$json" |
    sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' |
    head -n 1)"
  if [ -z "$tag" ]; then
    echo "无法从 GitHub Releases 响应中解析版本号。" >&2
    return 1
  fi
  printf '%s\n' "$tag"
}

# Appends BIN_DIR to shell startup files when it is not already configured.
configure_path() {
  profile_file="$1"
  [ -f "$profile_file" ] || return 0
  if grep -Fq "$BIN_DIR" "$profile_file" 2>/dev/null; then
    return 0
  fi
  {
    printf '\n%s\n' "$PATH_MARKER_BEGIN"
    printf 'export PATH="%s:$PATH"\n' "$BIN_DIR"
    printf '%s\n' "$PATH_MARKER_END"
  } >>"$profile_file"
}

require_cmd uname
require_cmd tar
require_cmd mktemp

if [ -z "${VERSION:-}" ]; then
  echo "[biliTickerBuy] 正在查询最新版本..."
  VERSION="$(resolve_latest_version)"
else
  case "$VERSION" in
    v*) ;;
    *) VERSION="v$VERSION" ;;
  esac
fi

ASSET_NAME="biliTickerBuy-${VERSION}-${PLATFORM_KEY}.tar.gz"
ASSET_URL="https://github.com/$REPO/releases/download/$VERSION/$ASSET_NAME"

echo "[biliTickerBuy] 版本：$VERSION"
echo "[biliTickerBuy] 平台：$PLATFORM_KEY"
echo "[biliTickerBuy] 安装包：$ASSET_NAME"

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/btb-install.XXXXXX")"
cleanup() {
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT INT TERM

ARCHIVE_PATH="$TMP_DIR/biliTickerBuy.tar.gz"
echo "[biliTickerBuy] 正在下载..."
if ! download_with_fallback "$ASSET_URL" "$ARCHIVE_PATH"; then
  echo "下载失败：$ASSET_URL" >&2
  echo "请检查网络，或尝试设置 GH_PROXY=\"\" 直连 GitHub，或前往 Release 页面手动下载。" >&2
  exit 1
fi

EXTRACT_DIR="$TMP_DIR/extract"
mkdir -p "$EXTRACT_DIR"
if ! tar -xzf "$ARCHIVE_PATH" -C "$EXTRACT_DIR"; then
  echo "解压安装包失败。" >&2
  exit 1
fi

PACKAGE_DIR="$EXTRACT_DIR/biliTickerBuy-${VERSION}-${PLATFORM_KEY}"
if [ ! -x "$PACKAGE_DIR/btb-server" ]; then
  FOUND_BINARY="$(find "$EXTRACT_DIR" -maxdepth 2 -type f -name btb-server | head -n 1)"
  if [ -n "$FOUND_BINARY" ]; then
    PACKAGE_DIR="$(dirname "$FOUND_BINARY")"
  fi
fi
if [ -z "${PACKAGE_DIR:-}" ] || [ ! -x "$PACKAGE_DIR/btb-server" ] || [ ! -f "$PACKAGE_DIR/start.sh" ]; then
  echo "安装包内容不符合预期，未找到 btb-server 或 start.sh。" >&2
  exit 1
fi

echo "[biliTickerBuy] 正在安装到 $INSTALL_DIR..."
mkdir -p "$INSTALL_DIR" "$BIN_DIR"
rm -rf "$INSTALL_DIR/web"
cp -R "$PACKAGE_DIR/." "$INSTALL_DIR/"
chmod +x "$INSTALL_DIR/btb-server" "$INSTALL_DIR/btb" "$INSTALL_DIR/start.sh" 2>/dev/null || true

cat >"$LAUNCHER_PATH" <<EOF
#!/usr/bin/env sh
exec "$INSTALL_DIR/start.sh" "\$@"
EOF
chmod +x "$LAUNCHER_PATH"

configure_path "$HOME/.bashrc"
configure_path "$HOME/.zshrc"
if [ -f "$HOME/.profile" ]; then
  configure_path "$HOME/.profile"
fi

echo "[biliTickerBuy] 安装完成：$INSTALL_DIR"
echo "[biliTickerBuy] 当前版本：$VERSION"
echo "[biliTickerBuy] 启动命令：$LAUNCHER_PATH"
echo "[biliTickerBuy] 运行后访问终端输出的地址（默认从 http://127.0.0.1:7860 起，端口被占用时自动顺延）"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *)
    echo "[biliTickerBuy] 已将 $BIN_DIR 写入 shell 配置，请重新打开终端或执行：export PATH=\"$BIN_DIR:\$PATH\""
    ;;
esac
