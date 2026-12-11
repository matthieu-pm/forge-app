import { spawnSync } from "node:child_process"
import { resolve } from "node:path"

// Bundles the Tauri host as Forge.app and a DMG. Like `desktop:make`, the app
// origin is required. With FORGE_DESKTOP_UPDATE_BASE_URL, the build also embeds
// FORGE_DESKTOP_UPDATER_PUBKEY and writes a signed `Forge.app.tar.gz`, which
// needs TAURI_SIGNING_PRIVATE_KEY (and its password). Without it, the app never
// checks for updates and no updater bundle is made, as with an Electron build
// that has no update service. Signing and notarization use Tauri's
// APPLE_SIGNING_IDENTITY / APPLE_ID / APPLE_PASSWORD / APPLE_TEAM_ID; with none
// set, the app is signed ad hoc. Extra arguments go to `tauri build`.
const environment = process.env
const fail = (message) => {
  console.error(message)
  process.exit(1)
}

if (!environment.FORGE_DESKTOP_APP_ORIGIN?.trim()) {
  fail("FORGE_DESKTOP_APP_ORIGIN is required to bundle the Forge desktop app.")
}
const updates = Boolean(environment.FORGE_DESKTOP_UPDATE_BASE_URL?.trim())
const pubkey = environment.FORGE_DESKTOP_UPDATER_PUBKEY?.trim() ?? ""
if (updates && !pubkey) {
  fail("FORGE_DESKTOP_UPDATE_BASE_URL needs FORGE_DESKTOP_UPDATER_PUBKEY.")
}
if (updates && !environment.TAURI_SIGNING_PRIVATE_KEY?.trim()) {
  fail("Signed updater bundles need TAURI_SIGNING_PRIVATE_KEY.")
}

// The CLI checks each updater signature against the configured public key.
// The copyright year follows the build, as in forge.config.ts.
const config = {
  bundle: {
    copyright: `Copyright © ${new Date().getFullYear()} Forge`,
    ...(updates ? {} : { createUpdaterArtifacts: false }),
  },
  ...(updates ? { plugins: { updater: { pubkey } } } : {}),
}
const result = spawnSync(
  "tauri",
  [
    "build",
    "--bundles",
    "app,dmg",
    "--config",
    JSON.stringify(config),
    ...process.argv.slice(2),
  ],
  {
    cwd: resolve(import.meta.dirname, "../rust/crates/forge-desktop"),
    stdio: "inherit",
    env: environment,
  }
)
process.exit(result.status ?? 1)
