#!/usr/bin/env node
// Qualifies forge-recovery's deletion journal (R2Journal) against a loopback
// MinIO server: conditional writes, listing, deletes and signed records.
//
//   node scripts/qualify-recovery-journal-minio.mjs [--minio <binary>]
//
// MinIO no longer publishes community binaries. Without --minio, the script
// uses a binary extracted from Homebrew's bottle, which avoids a machine-wide
// install:
//   brew fetch --force-bottle minio
//   tar -xzf "$(brew --cache --force-bottle minio)" -C .forge/rust-rewrite/minio-download/x
// No R2 account, production bucket or credential is read. MinIO runs with
// random credentials and a throwaway data directory, both deleted afterwards.
import { spawn, spawnSync } from "node:child_process"
import { randomBytes } from "node:crypto"
import { existsSync, mkdirSync, readdirSync, rmSync } from "node:fs"
import { createServer } from "node:net"
import { join, resolve } from "node:path"

const root = resolve(import.meta.dirname, "..")
const work = join(root, ".forge/rust-rewrite/m5-minio")

function bundledMinio() {
  const base = join(root, ".forge/rust-rewrite/minio-download/x/minio")
  if (!existsSync(base)) return undefined
  for (const version of readdirSync(base).sort().reverse()) {
    const binary = join(base, version, "bin/minio")
    if (existsSync(binary)) return binary
  }
}

function freePort() {
  return new Promise((done, fail) => {
    const server = createServer()
    server.once("error", fail)
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address()
      server.close(() => done(port))
    })
  })
}

async function waitForHealth(url) {
  for (let attempt = 0; attempt < 100; attempt++) {
    try {
      if ((await fetch(url)).ok) return
    } catch {
      // Not listening yet.
    }
    await new Promise((done) => setTimeout(done, 200))
  }
  throw new Error("MinIO did not become healthy.")
}

const flag = process.argv.indexOf("--minio")
const minio = flag > 0 ? process.argv[flag + 1] : bundledMinio()
if (!minio || !existsSync(minio))
  throw new Error("No MinIO binary. Pass --minio or extract Homebrew's bottle.")

rmSync(work, { recursive: true, force: true })
mkdirSync(join(work, "data"), { recursive: true })
const [port, consolePort] = [await freePort(), await freePort()]
// R2Journal's shape checks require a 32-character hex access key and a secret
// of at least 32 characters, as R2 issues them.
const accessKey = randomBytes(16).toString("hex")
const secretKey = randomBytes(30).toString("base64url")
const server = spawn(
  minio,
  [
    "server",
    join(work, "data"),
    "--address",
    `127.0.0.1:${port}`,
    "--console-address",
    `127.0.0.1:${consolePort}`,
    "--quiet",
  ],
  {
    env: {
      PATH: process.env.PATH,
      HOME: work,
      MINIO_ROOT_USER: accessKey,
      MINIO_ROOT_PASSWORD: secretKey,
      MINIO_BROWSER: "off",
    },
    stdio: "inherit",
  }
)
let status = 1
try {
  const endpoint = `http://127.0.0.1:${port}`
  await waitForHealth(`${endpoint}/minio/health/live`)
  console.log(
    spawnSync(minio, ["--version"], { encoding: "utf8" }).stdout.split("\n")[0]
  )
  const test = spawnSync(
    "cargo",
    [
      "test",
      "-p",
      "forge-recovery",
      "--test",
      "minio",
      "--locked",
      "--",
      "--ignored",
      "--nocapture",
    ],
    {
      cwd: root,
      stdio: "inherit",
      env: {
        ...process.env,
        FORGE_RECOVERY_MINIO_ENDPOINT: endpoint,
        FORGE_RECOVERY_MINIO_ACCESS_KEY: accessKey,
        FORGE_RECOVERY_MINIO_SECRET_KEY: secretKey,
      },
    }
  )
  status = test.status ?? 1
} finally {
  server.kill("SIGTERM")
  await new Promise((done) => server.once("exit", done))
  rmSync(work, { recursive: true, force: true })
}
process.exitCode = status
