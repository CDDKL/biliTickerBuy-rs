#!/usr/bin/env sh
set -eu

# Starts btb-server from the package directory so data files land beside the app.
SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
cd "$SCRIPT_DIR"
exec ./btb-server "$@"
