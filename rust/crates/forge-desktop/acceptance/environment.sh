#!/usr/bin/env bash
# Starts or stops the isolated environment for packaged acceptance:
# a disposable loopback PostgreSQL with the reference migrations, one seeded
# test account, the Rust server, and the local HTTPS origins from origin.ts.
#
#   environment.sh start   # needs FORGE_ACCEPTANCE_SECRETS (see README.md)
#   FORGE_ACCEPTANCE_UI=react environment.sh start   # serve apps/forge/dist/spa
#   environment.sh stop
#
# Nothing here reads DATABASE_URL or any real credential. Stop only signals the
# PIDs this script recorded.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
HERE="$ROOT/rust/crates/forge-desktop/acceptance"
STATE="${FORGE_ACCEPTANCE_DIR:-$ROOT/.forge/rust-rewrite/4e-acceptance/env}"
SECRETS="${FORGE_ACCEPTANCE_SECRETS:-$HOME/.forge-4e-acceptance-secrets}"
PG_PORT="${FORGE_ACCEPTANCE_PG_PORT:-47432}"
RUST_PORT="${FORGE_ACCEPTANCE_RUST_PORT:-47100}"
APP_PORT="${FORGE_ACCEPTANCE_APP_PORT:-47443}"
DOWNLOAD_PORT="${FORGE_ACCEPTANCE_DOWNLOAD_PORT:-47444}"
UI="${FORGE_ACCEPTANCE_UI:-fixture}"
SPA_DIR="$ROOT/apps/forge/dist/spa"
TEST_EMAIL="desktop-acceptance@forge.test"
TEST_PASSWORD="forge-4e-acceptance-password"
RELEASE_SECRET="forge-4e-acceptance-release-secret"

stop() {
  for name in origin server; do
    if [[ -f "$STATE/$name.pid" ]]; then
      kill "$(cat "$STATE/$name.pid")" 2>/dev/null || true
      rm -f "$STATE/$name.pid"
    fi
  done
  if [[ -d "$STATE/pgdata" ]]; then
    pg_ctl -D "$STATE/pgdata" -m fast stop >/dev/null 2>&1 || true
  fi
}

start() {
  mkdir -p "$STATE"
  stop
  rm -rf "$STATE/pgdata" "$STATE/store"
  mkdir -p "$STATE/store"
  : >"$STATE/requests.jsonl"

  initdb -D "$STATE/pgdata" -A trust -U forge_acceptance --no-locale --encoding=UTF8 >"$STATE/postgres-init.log" 2>&1
  pg_ctl -D "$STATE/pgdata" -l "$STATE/postgres.log" -o "-h 127.0.0.1 -p $PG_PORT -c unix_socket_directories=''" -w start >/dev/null
  local database="postgresql://forge_acceptance@127.0.0.1:$PG_PORT/postgres"
  python3 - "$ROOT" >"$STATE/migrations.sql" <<'PY'
import json, sys
from pathlib import Path
root = Path(sys.argv[1])
journal = json.loads((root / "apps/forge/drizzle/meta/_journal.json").read_text())
for entry in journal["entries"]:
    print("BEGIN;\n" + (root / "apps/forge/drizzle" / f'{entry["tag"]}.sql').read_text() + "\nCOMMIT;")
PY
  psql -X -q -v ON_ERROR_STOP=1 --dbname "$database" -f "$STATE/migrations.sql" >"$STATE/migrations.log" 2>&1

  # Better Auth's scrypt format, as forge-identity verifies it.
  local hash
  hash="$(bun -e '
    const { randomBytes, scryptSync } = require("node:crypto")
    const salt = randomBytes(16).toString("hex")
    const key = scryptSync(process.argv[1].normalize("NFKC"), salt, 64, { N: 16384, r: 16, p: 1, maxmem: 64 * 1024 * 1024 })
    console.log(`${salt}:${key.toString("hex")}`)
  ' "$TEST_PASSWORD")"
  psql -X -q -v ON_ERROR_STOP=1 --dbname "$database" <<SQL
INSERT INTO "user" (id, name, email, email_verified) VALUES ('desktop-acceptance-user', 'Desktop Acceptance', '$TEST_EMAIL', true);
INSERT INTO account (id, account_id, provider_id, user_id, password)
VALUES ('desktop-acceptance-account', 'desktop-acceptance-user', 'credential', 'desktop-acceptance-user', '$hash');
SQL

  local spa=()
  if [[ "$UI" == react ]]; then
    [[ -f "$SPA_DIR/index.html" ]] || { echo "Build the SPA first: (cd apps/forge && bun run build:spa)" >&2; return 1; }
    spa=(FORGE_SPA_DIR="$SPA_DIR")
  fi

  (cd "$ROOT" && cargo build -q -p forge-server --bin forge-server)
  env -i PATH="$PATH" HOME="$HOME" ${spa[@]+"${spa[@]}"} \
    DATABASE_URL="$database" \
    BETTER_AUTH_URL="https://localhost:$APP_PORT" \
    BETTER_AUTH_SECRET="forge-4e-acceptance-auth-secret-0123456789" \
    FORGE_RUST_BIND="127.0.0.1:$RUST_PORT" \
    FORGE_DESKTOP_RELEASE_API_SECRET="$RELEASE_SECRET" \
    FORGE_DESKTOP_DOWNLOAD_ORIGIN="https://localhost:$DOWNLOAD_PORT" \
    "$ROOT/target/debug/forge-server" >"$STATE/server.log" 2>&1 &
  echo $! >"$STATE/server.pid"

  FORGE_ACCEPTANCE_RUST_ORIGIN="http://127.0.0.1:$RUST_PORT" \
    FORGE_ACCEPTANCE_STORE="$STATE/store" \
    FORGE_ACCEPTANCE_LOG="$STATE/requests.jsonl" \
    FORGE_ACCEPTANCE_TLS_CERT="$SECRETS/server.pem" \
    FORGE_ACCEPTANCE_TLS_KEY="$SECRETS/server.key" \
    FORGE_ACCEPTANCE_APP_PORT="$APP_PORT" \
    FORGE_ACCEPTANCE_DOWNLOAD_PORT="$DOWNLOAD_PORT" \
    R2_DESKTOP_RELEASE_BUCKET="forge-desktop-acceptance" \
    FORGE_ACCEPTANCE_UI="$UI" \
    bun "$HERE/origin.ts" >"$STATE/origin.log" 2>&1 &
  echo $! >"$STATE/origin.pid"

  for _ in $(seq 60); do
    if curl -fsS --cacert "$SECRETS/ca.pem" "https://localhost:$APP_PORT/api/health/live" >/dev/null 2>&1; then
      echo "Acceptance origin https://localhost:$APP_PORT is up (account $TEST_EMAIL)."
      return 0
    fi
    sleep 1
  done
  echo "The acceptance environment did not start; see $STATE." >&2
  return 1
}

case "${1:-}" in
  start) start ;;
  stop) stop ;;
  *) echo "usage: $0 start|stop" >&2; exit 2 ;;
esac
