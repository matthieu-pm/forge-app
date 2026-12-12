# Packaged Tauri acceptance

Runs the packaged `Forge.app` against a local HTTPS origin served in front of
the Rust server, with a disposable PostgreSQL and a fake release bucket. It
never touches production, a real provider account, or a real signing key.

| Piece | Where |
| --- | --- |
| PostgreSQL (reference migrations, one seeded account) | `127.0.0.1:47432` |
| `forge-server` | `127.0.0.1:47100` |
| App origin: `/api/*` proxied to Rust, fixture pages otherwise | `https://localhost:47443` |
| Download origin: fake R2 (PUT/HEAD) and public `/desktop/…` | `https://localhost:47444` |

With `FORGE_ACCEPTANCE_UI=react` (after `cd apps/forge && bun run build:spa`),
the Rust server serves the real React SPA through `FORGE_SPA_DIR` and the app
origin forwards every path, WebSockets included. Otherwise
`fixture/index.html` stands in for the React UI. It shows the
host version, capabilities and session, and has buttons for every host command
the checks use. `?acceptance=<button id>` presses one of those buttons on
load, so a deep link such as `forge://inbox?acceptance=notify` starts a check
without pointer input. `fixture/auth-desktop.html` stands in for `/auth/desktop`.
Every request is logged as JSON lines to
`.forge/rust-rewrite/4e-acceptance/env/requests.jsonl`, and each line the
fixture page logs is posted there too (`"method":"LOG"`).

## Secrets (outside the repository)

Create these in `~/.forge-4e-acceptance-secrets` (mode 700), or point
`FORGE_ACCEPTANCE_SECRETS` elsewhere. Never commit them.

```sh
cd ~/.forge-4e-acceptance-secrets
# Throwaway updater key; the password is only for this key.
bunx tauri signer generate -w updater.key -p forge-4e-throwaway
# Local CA and a leaf for localhost.
openssl req -x509 -newkey rsa:2048 -nodes -days 30 -keyout ca.key -out ca.pem \
  -subj "/CN=Forge 4e local test CA $(date +%Y%m%d%H%M)" \
  -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign"
openssl req -newkey rsa:2048 -nodes -keyout server.key -out server.csr -subj "/CN=localhost"
openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 30 -out server.pem \
  -extfile <(printf 'subjectAltName=DNS:localhost,DNS:*.localhost,DNS:forge-desktop-acceptance.localhost,IP:127.0.0.1,IP:::1\nextendedKeyUsage=serverAuth')
```

WKWebView and the updater use the system trust store, so the CA must be
trusted in the login keychain while the checks run, and removed afterwards:

```sh
security add-trusted-cert -r trustRoot -p ssl -k ~/Library/Keychains/login.keychain-db ca.pem
# afterwards
security remove-trusted-cert ca.pem && security delete-certificate -c "<CA common name>"
```

`build-env.sh` in the same directory unsets every `APPLE_*` variable and
exports `FORGE_DESKTOP_APP_ORIGIN=https://localhost:47443`,
`FORGE_DESKTOP_UPDATE_BASE_URL=https://localhost:47443/api/desktop/updates`,
`FORGE_DESKTOP_UPDATER_PUBKEY` (the `.pub` file contents),
`TAURI_SIGNING_PRIVATE_KEY` and its password.

## Run

```sh
rust/crates/forge-desktop/acceptance/environment.sh start

# Build two versions. The bundle version comes from apps/forge/package.json;
# bump it locally for the second build and restore it afterwards.
source ~/.forge-4e-acceptance-secrets/build-env.sh
bun run desktop:tauri:bundle -- --target aarch64-apple-darwin
cd apps/forge && bun scripts/desktop-release/prepare-candidate.ts --host tauri \
  --bundle-dir ../../target/aarch64-apple-darwin/release/bundle
# Copy release-candidate/darwin/arm64 to .forge/rust-rewrite/4e-acceptance/candidates/<version>/arm64

rust/crates/forge-desktop/acceptance/release.sh upload 0.1.0
rust/crates/forge-desktop/acceptance/release.sh promote 0.1.0
rust/crates/forge-desktop/acceptance/release.sh pause 0.1.1 0.1.0   # rollback
```

`release.sh` runs the real `upload-candidate.ts` and `change-release-state.ts`.
`release-script-preload.ts` replaces only their environment validation, which
refuses loopback origins by design. `stage-release.ts` adds x64 placeholders,
because a release needs both architectures and this Mac builds arm64 only.

Install a copy of the bundle outside `target/` and open it by path, so links
and updates reach that copy and not another Forge on the machine:

```sh
open -a "$PWD/.forge/rust-rewrite/4e-acceptance/install/Forge.app" 'forge://inbox'
osascript -e 'tell application "<that path>" to quit'
```

## Clean up

```sh
rust/crates/forge-desktop/acceptance/environment.sh stop
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister \
  -u .forge/rust-rewrite/4e-acceptance/install/Forge.app
```

Then remove the trusted CA as shown above.
