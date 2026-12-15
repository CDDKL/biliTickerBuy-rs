#!/usr/bin/env bash
# Builds a double-clickable biliTickerBuy.app bundle from the current checkout.
set -euo pipefail

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
REPO_ROOT="$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)"
APP_NAME="biliTickerBuy"
BUNDLE_ID="com.cddkl.bilitickerbuy"
VERSION="$(sed -n 's/^[[:space:]]*"version":[[:space:]]*"\([^"]*\)".*/\1/p' "$REPO_ROOT/package.json" | head -n 1)"
VERSION="${VERSION:-0.2.0}"
DEST=""
BUILD=0
STAGING_DIR=""

# Prints usage and supported flags.
usage() {
  cat <<EOF
Usage: $(basename "$0") [--build] [--dest <path>]

Builds ${APP_NAME}.app from target/release and apps/webui/dist.

Options:
  --build        Rebuild the Web UI and Rust release binaries before packaging.
  --dest PATH    Install to PATH (default: /Applications/${APP_NAME}.app when writable,
                 otherwise \$HOME/Applications/${APP_NAME}.app).
  -h, --help     Show this help.
EOF
}

# Parses command-line flags for destination and optional rebuild.
parse_args() {
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --build)
        BUILD=1
        shift
        ;;
      --dest)
        if [[ $# -lt 2 ]]; then
          echo "error: --dest requires a path" >&2
          exit 2
        fi
        DEST="$2"
        shift 2
        ;;
      -h|--help)
        usage
        exit 0
        ;;
      *)
        echo "error: unknown option: $1" >&2
        usage >&2
        exit 2
        ;;
    esac
  done
}

# Picks the default install location, preferring /Applications when writable.
default_dest() {
  if [[ -w /Applications ]]; then
    printf '%s\n' "/Applications/${APP_NAME}.app"
  else
    mkdir -p "${HOME}/Applications"
    printf '%s\n' "${HOME}/Applications/${APP_NAME}.app"
  fi
}

# Removes the temporary staging directory on exit.
cleanup() {
  if [[ -n "$STAGING_DIR" && -d "$STAGING_DIR" ]]; then
    rm -rf "$STAGING_DIR"
  fi
}

# Rebuilds the Web UI and release Rust binaries when --build is requested.
build_artifacts() {
  echo "==> Building Web UI"
  if command -v vp >/dev/null 2>&1; then
    (cd "$REPO_ROOT" && vp run webui#build)
  else
    (cd "$REPO_ROOT" && pnpm exec vp run webui#build)
  fi
  echo "==> Building Rust release binaries"
  (cd "$REPO_ROOT" && cargo build --release --locked -p btb-server -p btb-cli)
}

# Verifies that the inputs required for packaging exist on disk.
check_inputs() {
  if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "error: macOS app bundles can only be packaged on macOS" >&2
    exit 1
  fi
  if [[ ! -x "$SCRIPT_DIR/app-launcher.sh" ]]; then
    echo "error: missing launcher script: $SCRIPT_DIR/app-launcher.sh" >&2
    exit 1
  fi
  if [[ ! -f "$SCRIPT_DIR/main.swift" ]]; then
    echo "error: missing app source: $SCRIPT_DIR/main.swift" >&2
    exit 1
  fi
  if ! command -v swiftc >/dev/null 2>&1; then
    echo "error: swiftc is required to build the macOS app executable (install Xcode Command Line Tools)" >&2
    exit 1
  fi
  if [[ ! -x "$REPO_ROOT/target/release/btb-server" || ! -x "$REPO_ROOT/target/release/btb" ]]; then
    echo "error: release binaries not found under target/release; run with --build or cargo build --release --locked -p btb-server -p btb-cli" >&2
    exit 1
  fi
  if [[ ! -f "$REPO_ROOT/apps/webui/dist/index.html" ]]; then
    echo "error: Web UI build not found under apps/webui/dist; run with --build or vp run webui#build" >&2
    exit 1
  fi
}

# Copies the repository icon into Resources, generating a .icns from PNG if needed.
stage_icon() {
  local resources_dir="$1"
  if [[ -f "$REPO_ROOT/assets/icon.icns" ]]; then
    cp "$REPO_ROOT/assets/icon.icns" "$resources_dir/icon.icns"
    return 0
  fi
  if [[ -f "$REPO_ROOT/assets/icon.png" ]] && command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
    local tmp_iconset
    tmp_iconset="$(mktemp -d)"
    mkdir -p "$tmp_iconset/icon.iconset"
    local size
    for size in 16 32 128 256 512; do
      sips -z "$size" "$size" "$REPO_ROOT/assets/icon.png" --out "$tmp_iconset/icon.iconset/icon_${size}x${size}.png" >/dev/null
      sips -z "$((size * 2))" "$((size * 2))" "$REPO_ROOT/assets/icon.png" --out "$tmp_iconset/icon.iconset/icon_${size}x${size}@2x.png" >/dev/null
    done
    if ! iconutil -c icns "$tmp_iconset/icon.iconset" -o "$resources_dir/icon.icns" >/dev/null 2>&1; then
      rm -f "$resources_dir/icon.icns"
      echo "warning: could not generate icon.icns from assets/icon.png" >&2
    fi
    rm -rf "$tmp_iconset"
  fi
}

# Writes the app manifest with executable, bundle identity, and version metadata.
write_info_plist() {
  local app_dir="$1"
  cat >"$app_dir/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>zh_CN</string>
  <key>CFBundleDisplayName</key>
  <string>${APP_NAME}</string>
  <key>CFBundleExecutable</key>
  <string>${APP_NAME}</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundleIdentifier</key>
  <string>${BUNDLE_ID}</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>${APP_NAME}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF
  printf 'APPL????' >"$app_dir/Contents/PkgInfo"
  if command -v plutil >/dev/null 2>&1; then
    plutil -lint "$app_dir/Contents/Info.plist" >/dev/null
  fi
}

# Assembles the complete app bundle inside the staging directory.
stage_bundle() {
  local app_dir="$1"
  mkdir -p "$app_dir/Contents/MacOS" "$app_dir/Contents/Resources"
  echo "==> Compiling native app launcher"
  if ! swiftc -O -framework AppKit "$SCRIPT_DIR/main.swift" -o "$app_dir/Contents/MacOS/${APP_NAME}"; then
    echo "error: failed to compile $SCRIPT_DIR/main.swift" >&2
    exit 1
  fi
  chmod 755 "$app_dir/Contents/MacOS/${APP_NAME}"
  cp "$SCRIPT_DIR/app-launcher.sh" "$app_dir/Contents/Resources/app-launcher.sh"
  chmod 755 "$app_dir/Contents/Resources/app-launcher.sh"
  cp "$REPO_ROOT/target/release/btb-server" "$app_dir/Contents/Resources/btb-server"
  cp "$REPO_ROOT/target/release/btb" "$app_dir/Contents/Resources/btb"
  chmod 755 "$app_dir/Contents/Resources/btb-server" "$app_dir/Contents/Resources/btb"
  cp -R "$REPO_ROOT/apps/webui/dist" "$app_dir/Contents/Resources/web"
  stage_icon "$app_dir/Contents/Resources"
  write_info_plist "$app_dir"
}

# Ad-hoc signs the installed bundle when codesign is available (best effort).
sign_bundle() {
  local app_dir="$1"
  if ! command -v codesign >/dev/null 2>&1; then
    return 0
  fi
  if xattr -cr "$app_dir" 2>/dev/null && codesign --force --deep --sign - "$app_dir" >/dev/null 2>&1; then
    return 0
  fi
  echo "warning: ad-hoc code signing failed; local launch still works without quarantine" >&2
}

parse_args "$@"
if [[ -z "$DEST" ]]; then
  DEST="$(default_dest)"
fi
if [[ "$BUILD" == "1" ]]; then
  build_artifacts
fi
check_inputs

trap cleanup EXIT
STAGING_DIR="$(mktemp -d "${TMPDIR:-/tmp}/${APP_NAME}.XXXXXX")"
APP_STAGE="$STAGING_DIR/${APP_NAME}.app"
echo "==> Assembling ${APP_NAME}.app (version ${VERSION})"
stage_bundle "$APP_STAGE"

mkdir -p "$(dirname -- "$DEST")"
rm -rf "$DEST"
mv "$APP_STAGE" "$DEST"
sign_bundle "$DEST"

# Refresh LaunchServices metadata so Finder picks up the app name and icon.
if [[ -x /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister ]]; then
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$DEST" >/dev/null 2>&1 || true
fi

echo "Built: ${DEST}"
echo "Launch: open \"${DEST}\" (or double-click in Finder)"
echo "Data:  ${HOME}/.local/share/biliTickerBuy"
echo "Logs:  ${HOME}/Library/Logs/biliTickerBuy/"
