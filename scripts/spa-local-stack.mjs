#!/usr/bin/env node
// Runs the standalone React SPA against the Rust server on a disposable,
// loopback-only PostgreSQL, for browser acceptance (milestone 4b).
//
//   node scripts/spa-local-stack.mjs up          # Postgres, Rust and the Vite SPA
//   node scripts/spa-local-stack.mjs up --built  # Rust serves apps/forge/dist/spa
//   node scripts/spa-local-stack.mjs down        # stop them and delete the data
//
// Nothing reads DATABASE_URL, provider keys or the repository's .env secrets.
// Agents use the fixture runtime and files stay on local disk. Two verified
// accounts are seeded because the stack has no mail provider for sign-up links.
import { execFileSync, spawn } from "node:child_process"
import { randomBytes, randomUUID, scryptSync } from "node:crypto"
import {
  existsSync,
  mkdirSync,
  openSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs"
import { createServer } from "node:net"
import { join, resolve } from "node:path"

const root = resolve(import.meta.dirname, "..")
const stack = join(root, ".forge/spa-stack")
const statePath = join(stack, "state.json")
// Homebrew PostgreSQL 17 fails to start ("postmaster became multithreaded")
// without an explicit UTF-8 locale.
const postgresEnv = { ...process.env, LC_ALL: "en_US.UTF-8" }
export const accounts = [
  {
    name: "Ada Fixture",
    email: "ada@spa.forge.test",
    password: "fixture-password-ada",
  },
  {
    name: "Grace Fixture",
    email: "grace@spa.forge.test",
    password: "fixture-password-grace",
  },
]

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

function psql(url, sql) {
  const file = join(stack, `statement-${randomUUID()}.sql`)
  writeFileSync(file, sql)
  try {
    execFileSync(
      "psql",
      ["-X", "-q", "-v", "ON_ERROR_STOP=1", "--dbname", url, "-f", file],
      {
        env: postgresEnv,
        stdio: ["ignore", "ignore", "inherit"],
      }
    )
  } finally {
    rmSync(file, { force: true })
  }
}

// Better Auth's credential hash: hex salt, scrypt N=16384 r=16 p=1, NFKC.
function passwordHash(password) {
  const salt = randomBytes(16).toString("hex")
  const key = scryptSync(password.normalize("NFKC"), salt, 64, {
    N: 16384,
    r: 16,
    p: 1,
    maxmem: 128 * 1024 * 1024,
  })
  return `${salt}:${key.toString("hex")}`
}

function literal(value) {
  return `'${String(value).replaceAll("'", "''")}'`
}

async function waitFor(url, label) {
  for (let attempt = 0; attempt < 600; attempt++) {
    try {
      const response = await fetch(url)
      if (response.status < 500) return
    } catch {
      // Not listening yet.
    }
    await new Promise((done) => setTimeout(done, 500))
  }
  throw new Error(`${label} did not start; see ${stack}/*.log`)
}

function background(command, args, env, log, cwd = root) {
  const output = openSync(join(stack, log), "a")
  const child = spawn(command, args, {
    cwd,
    env,
    detached: true,
    stdio: ["ignore", output, output],
  })
  child.unref()
  return child.pid
}

async function up(built) {
  if (existsSync(statePath)) {
    console.error("The SPA stack is already up; run down first.")
    process.exit(1)
  }
  mkdirSync(stack, { recursive: true })
  const pgPort = await freePort()
  const rustPort = await freePort()
  const spaPort = built
    ? rustPort
    : Number(process.env.FORGE_SPA_PORT ?? (await freePort()))
  const data = join(stack, "postgres")
  const state = { pgPort, rustPort, spaPort, data, pids: [] }
  writeFileSync(statePath, JSON.stringify(state, null, 2))
  execFileSync(
    "initdb",
    [
      "-D",
      data,
      "-A",
      "trust",
      "-U",
      "forge_spa",
      "--no-locale",
      "--encoding=UTF8",
    ],
    { env: postgresEnv, stdio: "ignore" }
  )
  execFileSync(
    "pg_ctl",
    // Loopback TCP only: the worktree path is too long for a Unix socket.
    [
      "-D",
      data,
      "-l",
      join(stack, "postgres.log"),
      "-o",
      `-h 127.0.0.1 -p ${pgPort} -c unix_socket_directories=`,
      "-w",
      "start",
    ],
    { env: postgresEnv, stdio: "ignore" }
  )
  const database = `postgresql://forge_spa@127.0.0.1:${pgPort}/postgres`
  const migrations = join(root, "apps/forge/drizzle")
  const journal = JSON.parse(
    readFileSync(join(migrations, "meta/_journal.json"), "utf8")
  )
  psql(
    database,
    journal.entries
      .map(
        (entry) =>
          `BEGIN;\n${readFileSync(join(migrations, `${entry.tag}.sql`), "utf8")}\nCOMMIT;\n`
      )
      .join("\n")
  )
  psql(
    database,
    accounts
      .map((account) => {
        const id = randomUUID()
        return `INSERT INTO "user"(id,name,email,email_verified) VALUES(${literal(id)},${literal(account.name)},${literal(account.email)},true);
INSERT INTO account(id,account_id,provider_id,user_id,password) VALUES(${literal(randomUUID())},${literal(id)},'credential',${literal(id)},${literal(passwordHash(account.password))});`
      })
      .join("\n")
  )

  execFileSync("cargo", ["build", "-p", "forge-server", "--locked"], {
    cwd: root,
    stdio: "inherit",
  })
  const origin = `http://localhost:${spaPort}`
  const secret = () => randomBytes(32).toString("hex")
  const rustEnv = {
    PATH: process.env.PATH,
    HOME: process.env.HOME,
    DATABASE_URL: database,
    BETTER_AUTH_URL: origin,
    // The same SPA reached by IP must still pass the origin checks.
    FORGE_SPA_ORIGINS: `http://127.0.0.1:${spaPort}`,
    ...(built && { FORGE_SPA_DIR: join(root, "apps/forge/dist/spa") }),
    BETTER_AUTH_SECRET: secret(),
    FORGE_RUST_BIND: `127.0.0.1:${rustPort}`,
    FORGE_ENVIRONMENT: "development",
    FORGE_AGENT_BLOB_ADAPTER: "local",
    FORGE_AGENT_ARTIFACT_DIRECTORY: join(stack, "files"),
    FORGE_AGENT_ARTIFACT_SECRET: secret(),
    FORGE_MODEL_CREDENTIAL_KEK: randomBytes(32).toString("base64"),
    AGENT_FAKE_RUNTIME_ENABLED: "true",
    // A placeholder managed model, as in the Rust agent tests, so Auto routes
    // to the fixture runtime. No runtime here calls a provider.
    OPENAI_API_KEY: "fixture-managed-key",
    FORGE_MANAGED_OPENAI_MODELS: "gpt-5",
    FORGE_PROFILE_EDITING_ENABLED: "true",
    FORGE_PERSONAL_PREFERENCE_SYNC_ENABLED: "true",
    // The same product features the Rust acceptance suite enables.
    FORGE_FEATURE_INITIATIVES: "true",
    FORGE_FEATURE_SAVED_VIEWS: "true",
    FORGE_PERSON_NAME_FORMATTING_ENABLED: "true",
    FORGE_SHARED_DOCUMENTS_ENABLED: "true",
    FORGE_TEAM_RESOURCES_ENABLED: "true",
    RUST_LOG: process.env.RUST_LOG ?? "info",
  }
  state.pids.push(
    background(join(root, "target/debug/forge-server"), [], rustEnv, "rust.log")
  )
  writeFileSync(statePath, JSON.stringify(state, null, 2))
  await waitFor(
    `http://127.0.0.1:${rustPort}/api/health/live`,
    "The Rust server"
  )
  if (!built) await startVite(state, rustPort, spaPort)
  console.log(
    JSON.stringify(
      { spa: origin, rust: `http://127.0.0.1:${rustPort}`, database, accounts },
      null,
      2
    )
  )
}

async function startVite(state, rustPort, spaPort) {
  const spaEnv = {
    PATH: process.env.PATH,
    HOME: process.env.HOME,
    FORGE_RUST_BIND: `127.0.0.1:${rustPort}`,
    FORGE_SPA_PORT: String(spaPort),
  }
  state.pids.push(
    background(
      join(root, "apps/forge/node_modules/.bin/vite"),
      ["--config", "vite.spa.config.ts", "--host", "localhost"],
      spaEnv,
      "spa.log",
      join(root, "apps/forge")
    )
  )
  writeFileSync(statePath, JSON.stringify(state, null, 2))
  await waitFor(`http://localhost:${spaPort}/login`, "The SPA dev server")
}

function down() {
  if (!existsSync(statePath)) return
  const state = JSON.parse(readFileSync(statePath, "utf8"))
  for (const pid of state.pids.reverse()) {
    try {
      // Each was started detached, so its process group holds only our children.
      process.kill(-pid, "SIGTERM")
    } catch {
      // Already stopped.
    }
  }
  if (existsSync(join(state.data, "postmaster.pid")))
    execFileSync("pg_ctl", ["-D", state.data, "-m", "fast", "-w", "stop"], {
      env: postgresEnv,
      stdio: "ignore",
    })
  for (const entry of readdirSync(stack))
    if (!entry.endsWith(".log"))
      rmSync(join(stack, entry), { recursive: true, force: true })
}

const command = process.argv[2]
if (command === "up")
  await up(process.argv.includes("--built")).catch((error) => {
    console.error(error.message)
    down()
    process.exitCode = 1
  })
else if (command === "down") down()
else {
  console.error("Usage: node scripts/spa-local-stack.mjs up [--built] | down")
  process.exitCode = 1
}
