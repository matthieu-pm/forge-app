#!/usr/bin/env bash
# Runs the real release scripts against the local acceptance environment.
#
#   release.sh upload  <version>               # stage + upload-candidate.ts
#   release.sh promote <version>               # change-release-state.ts promote
#   release.sh pause   <version> [fallback]    # change-release-state.ts pause
#
# The environment validation inside the scripts refuses loopback origins, so
# release-script-preload.ts replaces only that check; everything else is the
# scripts as shipped.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
HERE="$ROOT/rust/crates/forge-desktop/acceptance"
STATE="${FORGE_ACCEPTANCE_DIR:-$ROOT/.forge/rust-rewrite/4e-acceptance/env}"
CANDIDATES="$ROOT/.forge/rust-rewrite/4e-acceptance/candidates"
SECRETS="${FORGE_ACCEPTANCE_SECRETS:-$HOME/.forge-4e-acceptance-secrets}"

export NODE_EXTRA_CA_CERTS="$SECRETS/ca.pem"
export R2_ENDPOINT="https://localhost:${FORGE_ACCEPTANCE_DOWNLOAD_PORT:-47444}"
export R2_ACCESS_KEY_ID="forge-acceptance"
export R2_SECRET_ACCESS_KEY="forge-acceptance-not-a-secret"
export R2_DESKTOP_RELEASE_BUCKET="forge-desktop-acceptance"
export FORGE_DESKTOP_DOWNLOAD_ORIGIN="https://localhost:${FORGE_ACCEPTANCE_DOWNLOAD_PORT:-47444}"
export FORGE_RELEASE_API_ORIGIN="https://localhost:${FORGE_ACCEPTANCE_APP_PORT:-47443}"
export FORGE_DESKTOP_RELEASE_API_SECRET="forge-4e-acceptance-release-secret"

action="${1:?usage: release.sh upload|promote|pause <version> [fallback]}"
version="${2:?version required}"
cd "$ROOT/apps/forge"
preload=(--preload "$HERE/release-script-preload.ts")
case "$action" in
  upload)
    TAURI_SIGNING_PRIVATE_KEY="$(cat "$SECRETS/updater.key")" \
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD="forge-4e-throwaway" \
      bun "$HERE/stage-release.ts" "$version" "$CANDIDATES/$version/arm64"
    # Bun 1.3.5 rejects the local certificate on the AWS SDK's request path
    # (ERR_TLS_CERT_ALTNAME_INVALID) although curl, Bun's fetch and node:https
    # accept it. Verification is off for this one loopback upload process only;
    # promotion, the app and its updater verify TLS.
    NODE_TLS_REJECT_UNAUTHORIZED=0 FORGE_DESKTOP_RELEASE_NOTES="Forge $version local acceptance build." \
      bun "${preload[@]}" scripts/desktop-release/upload-candidate.ts
    rm -rf release-candidate
    ;;
  promote)
    CI_COMMIT_TAG="v$version" bun "${preload[@]}" scripts/desktop-release/change-release-state.ts promote
    ;;
  pause)
    CI_COMMIT_TAG="v$version" FORGE_DESKTOP_FALLBACK_VERSION="${3:-}" \
      bun "${preload[@]}" scripts/desktop-release/change-release-state.ts pause
    ;;
  *) echo "unknown action $action" >&2; exit 2 ;;
esac
