#!/usr/bin/env bash
set -euo pipefail

# Shipping check for biliTickerBuy-rs: waits for the GitHub Actions CI and
# Container Image workflows on the just-pushed commit to succeed, then confirms
# the published ghcr.io container manifest is publicly reachable.
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
REPO="$(git -C "$ROOT" remote get-url origin | sed -E 's#^.*github\.com[:/]##; s#\.git$##')"
SHA="${1:-$(git -C "$ROOT" rev-parse HEAD)}"
WORKFLOWS=("CI" "Container Image")
TIMEOUT_SECS="${SHIPPING_CHECK_TIMEOUT:-900}"
INTERVAL_SECS="${SHIPPING_CHECK_INTERVAL:-15}"

# Waits for one workflow run on the target commit to finish; returns 0 only on
# completed + success, and non-zero on failure or timeout.
wait_for_workflow() {
  local workflow="$1"
  local deadline=$(( $(date +%s) + TIMEOUT_SECS ))
  local line status conclusion
  while true; do
    line="$(
      gh run list --repo "$REPO" --workflow "$workflow" --commit "$SHA" --limit 1 \
        --json status,conclusion --jq '.[0] // empty | "\(.status) \(.conclusion // "")"' \
        2>/dev/null || true
    )"
    if [ -n "$line" ]; then
      status="${line%% *}"
      conclusion="${line#* }"
      if [ "$status" = "completed" ]; then
        if [ "$conclusion" = "success" ]; then
          echo "[shipping] $workflow: success ($SHA)"
          return 0
        fi
        echo "[shipping] $workflow: $conclusion ($SHA)" >&2
        return 1
      fi
    fi
    if [ "$(date +%s)" -ge "$deadline" ]; then
      echo "[shipping] timed out waiting for $workflow on $SHA" >&2
      return 1
    fi
    sleep "$INTERVAL_SECS"
  done
}

for workflow in "${WORKFLOWS[@]}"; do
  wait_for_workflow "$workflow"
done

# Confirm the latest container image manifest is publicly reachable when Docker is available.
if command -v docker >/dev/null 2>&1; then
  docker manifest inspect ghcr.io/cddkl/bilitickerbuy-rs:latest >/dev/null
  echo "[shipping] container manifest reachable"
fi

echo "[shipping] OK $SHA"
