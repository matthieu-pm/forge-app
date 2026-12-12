#!/usr/bin/env node
// Milestone 5: rehearse the move from main's TypeScript app to the Rust
// server on a disposable, loopback-only PostgreSQL cluster, then both
// rollbacks. Nothing here reads DATABASE_URL, .env files, provider keys or a
// registered Neon target. See docs/rust-cutover-runbook.md for the real order.
//
//   node scripts/rehearse-rust-cutover.mjs [--main <checkout>]
//
// <checkout> is a detached, installed checkout of main (default
// .forge/m5-main). Its app code seeds the database and reads it back, so
// "main" steps run main's own code. The report goes to
// .forge/rust-rewrite/milestone-5-rehearsal.json; exit 1 if any check fails.
import { execFileSync, spawn, spawnSync } from "node:child_process"
import { randomBytes } from "node:crypto"
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  openSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs"
import { createServer } from "node:net"
import { isDeepStrictEqual } from "node:util"
import { join, resolve } from "node:path"

const root = resolve(import.meta.dirname, "..")
const mainIndex = process.argv.indexOf("--main")
const main = resolve(
  mainIndex > 0 ? process.argv[mainIndex + 1] : join(root, ".forge/m5-main")
)
const work = join(root, ".forge/rust-rewrite/m5-rehearsal")
const reportPath = join(root, ".forge/rust-rewrite/milestone-5-rehearsal.json")
const branchApp = join(root, "apps/forge")
const mainApp = join(main, "apps/forge")
const helper = "scripts/rust-cutover-rehearsal.mjs"
// Receipt counts come from each tree's journal: main's migrations, then the
// rewrite's appended ones (renumbered after main's when main has moved on).
const journal = (app) => JSON.parse(readFileSync(join(app, "drizzle/meta/_journal.json"), "utf8")).entries
const mainEntries = journal(mainApp)
const branchEntries = journal(branchApp)
const appended = branchEntries.slice(mainEntries.length).map((entry) => entry.tag.slice(0, 4)).join("/")
const user = "forge_rehearsal"
// Homebrew PostgreSQL 17 needs an explicit UTF-8 locale to start.
const baseEnv = {
  PATH: process.env.PATH,
  HOME: process.env.HOME,
  TMPDIR: process.env.TMPDIR,
  LC_ALL: "en_US.UTF-8",
  LANG: "en_US.UTF-8",
}
const report = { started: new Date().toISOString(), checks: [] }
const children = []
let data

function check(step, ok, detail = {}) {
  report.checks.push({ step, ok: Boolean(ok), ...detail })
  console.log(`${ok ? "PASS" : "FAIL"} ${step}${detail.note ? ` — ${detail.note}` : ""}`)
  return ok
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

function run(command, args, options = {}) {
  const result = spawnSync(command, args, {
    env: { ...baseEnv, ...options.env },
    cwd: options.cwd ?? root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  })
  return { status: result.status, stdout: result.stdout ?? "", stderr: result.stderr ?? "" }
}

function must(command, args, options) {
  const result = run(command, args, options)
  if (result.status !== 0)
    throw new Error(`${command} ${args.join(" ")} exited ${result.status}: ${result.stderr.slice(-2000)}`)
  return result.stdout
}

function sql(url, text) {
  return must("psql", ["-X", "-q", "-At", "-v", "ON_ERROR_STOP=1", "--dbname", url, "-c", text]).trim()
}

/** Runs the helper inside one checkout; its last stdout line is JSON. */
function app(directory, command, ...args) {
  const output = must(
    "bun",
    ["--no-env-file", helper, command, ...args],
    { cwd: directory }
  )
  return JSON.parse(output.trim().split("\n").at(-1))
}

/** Row count and content digest of every table in the given schemas. */
function snapshot(url, schemas) {
  const tables = sql(
    url,
    `SELECT quote_ident(table_schema)||'.'||quote_ident(table_name) FROM information_schema.tables WHERE table_type='BASE TABLE' AND table_schema IN (${schemas.map((s) => `'${s}'`).join(",")}) ORDER BY 1`
  )
    .split("\n")
    .filter(Boolean)
  const result = {}
  for (const table of tables) {
    const [count, digest] = sql(
      url,
      `SELECT count(*)||'|'||coalesce(md5(string_agg(t::text, E'\\n' ORDER BY t::text)),'') FROM ${table} t`
    ).split("|")
    result[table] = { count: Number(count), digest }
  }
  return result
}

function changed(before, after) {
  const names = new Set([...Object.keys(before), ...Object.keys(after)])
  return [...names].filter((name) => !isDeepStrictEqual(before[name], after[name])).sort()
}

function background(command, args, env, log, cwd = root) {
  const child = spawn(command, args, {
    cwd,
    env: { ...baseEnv, ...env },
    stdio: ["ignore", openSync(join(work, log), "a"), openSync(join(work, log), "a")],
  })
  children.push(child)
  return child
}

async function waitFor(url) {
  for (let attempt = 0; attempt < 240; attempt++) {
    try {
      await fetch(url)
      return
    } catch {
      await new Promise((done) => setTimeout(done, 250))
    }
  }
  throw new Error(`${url} did not start`)
}

async function json(url, init) {
  const response = await fetch(url, init)
  const text = await response.text()
  let body
  try {
    body = JSON.parse(text)
  } catch {
    body = text
  }
  return { status: response.status, headers: response.headers, body }
}

function stop(child) {
  if (child.exitCode === null) child.kill("SIGTERM")
  return new Promise((done) => (child.exitCode === null ? child.once("exit", done) : done()))
}

async function signIn(origin, account, workspaceId) {
  const response = await fetch(`${origin}/api/auth/sign-in/email`, {
    method: "POST",
    headers: { "content-type": "application/json", origin },
    body: JSON.stringify({ email: account.email, password: account.password }),
  })
  const cookie = (response.headers.get("set-cookie") ?? "").split(";")[0]
  const headers = { cookie, origin, "content-type": "application/json" }
  await json(`${origin}/api/auth/organization/set-active`, {
    method: "POST",
    headers,
    body: JSON.stringify({ organizationId: workspaceId }),
  })
  return { status: response.status, cookie, headers }
}

/** Starts a turn and reads its event stream to the end (bounded). */
async function runTurn(origin, headers, threadId, message) {
  const response = await fetch(`${origin}/api/agent/runs`, {
    method: "POST",
    headers,
    body: JSON.stringify({ threadId, message, selectionMode: "auto" }),
    signal: AbortSignal.timeout(120_000),
  })
  const text = await response.text()
  const events = [...text.matchAll(/^event: (.+)$/gm)].map((match) => match[1])
  return { status: response.status, text, events }
}

/**
 * Main's own EVE runtime, built from the main checkout and served on
 * loopback in its eval fixture mode: a mock model and no provider keys.
 */
async function startEve() {
  const directory = join(main, "services/agent-runtime")
  for (const name of [".env", ".env.local", "services/agent-runtime/.env"])
    if (existsSync(join(main, name))) throw new Error(`${name} exists in the main checkout; the rehearsal reads no env files.`)
  const env = { FORGE_ENVIRONMENT: "development", EVE_EVAL_FIXTURE_MODE: "true" }
  must("node", ["scripts/run-with-root-env.mjs", "eve", "build"], { cwd: directory, env })
  const port = await freePort()
  background(
    "node",
    ["scripts/run-with-root-env.mjs", "eve", "start"],
    { ...env, PORT: String(port), HOST: "127.0.0.1", NITRO_HOST: "127.0.0.1", NITRO_PORT: String(port) },
    "eve-runtime.log",
    directory
  )
  const origin = `http://127.0.0.1:${port}`
  await waitFor(`${origin}/eve/v1/health`)
  return origin
}

async function rehearse() {
  if (!existsSync(join(mainApp, "node_modules")))
    throw new Error(`Install a detached main checkout at ${main} first (git worktree add --detach; bun install).`)
  rmSync(work, { recursive: true, force: true })
  mkdirSync(join(work, "backups"), { recursive: true })
  copyFileSync(join(branchApp, helper), join(mainApp, helper))
  report.main = must("git", ["-C", main, "rev-parse", "HEAD"]).trim()
  report.rewrite = must("git", ["rev-parse", "HEAD"]).trim()

  must("cargo", ["build", "--locked", "-p", "forge-server", "-p", "forge-agent-runtime", "--bins"])
  const bin = (name) => join(root, "target/debug", name)

  // A fresh cluster on a free loopback port; TCP only (long worktree paths).
  data = join(work, "postgres")
  const port = await freePort()
  must("initdb", ["-D", data, "-A", "trust", "-U", user, "--no-locale", "--encoding=UTF8"])
  must("pg_ctl", ["-D", data, "-l", join(work, "postgres.log"), "-o", `-h 127.0.0.1 -p ${port} -c unix_socket_directories=`, "-w", "start"])
  const server = `postgresql://${user}@127.0.0.1:${port}`
  for (const name of ["forge_app", "forge_runtime"]) sql(`${server}/postgres`, `CREATE DATABASE ${name}`)
  const appUrl = `${server}/forge_app`
  const runtimeUrl = `${server}/forge_runtime`

  // 1. Production today: main's migrations, data written by main's code.
  const mainMigrated = app(mainApp, "migrate", appUrl)
  check("main migrations applied", mainMigrated.receipts === mainEntries.length, { receipts: mainMigrated.receipts, expected: mainEntries.length })
  // Main's FOR-31 identity guards, when main carries them (0079 since #88).
  const guards = Number(sql(appUrl, "SELECT count(*) FROM pg_trigger WHERE tgname='forge_immutable_identity' AND NOT tgisinternal"))
  report.identityGuards = guards
  const mainSchema = app(mainApp, "schema", appUrl)
  check("main readiness and preflight accept main's schema", mainSchema.ready && mainSchema.preflight === "verified", mainSchema)
  const seeded = app(mainApp, "seed", appUrl)
  report.seed = { teams: seeded.teams.length, issues: seeded.issues.length, comments: seeded.comments.length, agentThread: seeded.agentThread.id }
  const [ada] = seeded.users
  const mainIssues = app(mainApp, "issues", appUrl, seeded.workspaceId, ada.id, ada.session)
  check("main reads its seeded issues", mainIssues.records.length === seeded.issues.length, { records: mainIssues.records.length })
  // Session IDs differ between main's seeded session and Rust's sign-in.
  // Main orders records by number only, so ties across teams have no defined
  // order; Rust breaks them by id. Compare in (number, id) order.
  const byNumber = (a, b) => a.issue.number - b.issue.number || a.issue.id.localeCompare(b.issue.id)
  const comparable = ({ workspaceId, userId, records, projects, cycles }) => ({
    workspaceId,
    userId,
    records: [...records].sort(byNumber),
    projects,
    cycles,
  })
  const before = snapshot(appUrl, ["public", "drizzle"])
  report.tables = Object.keys(before).length

  // 2. Backups: public + forge_hosted together, the runtime database separately.
  const appDump = join(work, "backups/forge_app.dump")
  const runtimeDump = join(work, "backups/forge_runtime.dump")
  must("pg_dump", ["-Fc", "--no-owner", "-f", appDump, appUrl])
  must("pg_dump", ["-Fc", "--no-owner", "-f", runtimeDump, runtimeUrl])
  check("backups taken", existsSync(appDump) && existsSync(runtimeDump))

  // 3. Preflight before the rewrite's migrations: Rust promotion must block.
  const preflightEnv = { VERCEL_ENV: "production", DATABASE_URL: appUrl }
  const blocked = run(bin("forge-production-schema"), [], { env: preflightEnv })
  check(`Rust preflight blocks before ${appended}`, blocked.status !== 0 && blocked.stderr.includes("blocked promotion"), { status: blocked.status })
  const branchBefore = app(branchApp, "schema", appUrl)
  check(`rewrite TS preflight blocks before ${appended}`, !branchBefore.ready && branchBefore.preflight.includes("blocked promotion"), branchBefore)

  // 4. The rewrite's public migrations, appended after main's.
  const migrated = app(branchApp, "migrate", appUrl)
  check("rewrite migrations appended", migrated.receipts === branchEntries.length && branchEntries.slice(0, mainEntries.length).every((entry, i) => entry.tag === mainEntries[i].tag && entry.when === mainEntries[i].when), { receipts: migrated.receipts, expected: branchEntries.length })
  const selection = sql(appUrl, "SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conname='thread_model_preferences_selection_check'")
  const kinds = sql(appUrl, "SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conname='desktop_release_artifacts_kind_check'")
  const signature = sql(appUrl, "SELECT count(*) FROM information_schema.columns WHERE table_name='desktop_release_artifacts' AND column_name='updater_signature'")
  check(
    `${appended} present`,
    !selection.includes("selected_connection_id IS NULL") && kinds.includes("tar.gz") && signature === "1",
    { selection, kinds }
  )
  const branchAfter = app(branchApp, "schema", appUrl)
  check("rewrite readiness and preflight accept the migrated schema", branchAfter.ready && branchAfter.preflight === "verified", branchAfter)
  const mainAfter = app(mainApp, "schema", appUrl)
  check("main still accepts the expanded schema", mainAfter.ready && mainAfter.preflight === "verified", mainAfter)
  const verified = run(bin("forge-production-schema"), [], { env: preflightEnv })
  check(`Rust preflight passes after ${appended}`, verified.status === 0 && verified.stdout.includes("Verified"), { status: verified.status })
  const migratedSnapshot = snapshot(appUrl, ["public", "drizzle"])
  const migrationDiff = changed(before, migratedSnapshot)
  check("public data unchanged by the migrations", isDeepStrictEqual(migrationDiff, ["drizzle.__drizzle_migrations"]), { changed: migrationDiff })

  // 5. Private schemas: forge_hosted in the app database, runtime journal v8.
  const hostedEnv = { DATABASE_URL: appUrl, FORGE_ENVIRONMENT: "development" }
  for (const attempt of [1, 2]) {
    const result = run(bin("forge-hosted"), ["migrate"], { env: hostedEnv })
    check(`forge-hosted migrate (${attempt})`, result.status === 0 && result.stdout.includes('"ok":true'), { status: result.status })
  }
  const hosted = run(bin("forge-hosted"), ["verify"], { env: hostedEnv })
  check("forge-hosted verify", hosted.status === 0, { status: hosted.status })
  const hostedDiff = changed(migratedSnapshot, snapshot(appUrl, ["public", "drizzle"]))
  check("public data unchanged by forge_hosted", hostedDiff.length === 0, { changed: hostedDiff })
  for (const attempt of [1, 2]) {
    const result = run(bin("forge-agent-runtime"), ["migrate"], { env: { FORGE_RUST_RUNTIME_DATABASE_URL: runtimeUrl } })
    check(`runtime journal migrate (${attempt})`, result.status === 0, { status: result.status })
  }
  const versions = sql(runtimeUrl, "SELECT string_agg(version::text, ',' ORDER BY version) FROM forge_runtime.migrations")
  check("runtime journal at version 8", versions === "1,2,3,4,5,6,7,8", { versions })

  // 6. Rust serves the migrated data. Native runtime first, then the web host.
  const [runtimePort, webPort] = [await freePort(), await freePort()]
  const secret = () => randomBytes(32).toString("hex")
  const channel = secret()
  const origin = `http://127.0.0.1:${webPort}`
  const runtime = background(bin("forge-agent-runtime"), ["serve"], {
    FORGE_RUST_RUNTIME_DATABASE_URL: runtimeUrl,
    FORGE_RUST_RUNTIME_BIND: `127.0.0.1:${runtimePort}`,
    FORGE_AGENT_CHANNEL_SECRET: channel,
    FORGE_APP_ORIGIN: origin,
    FORGE_ENVIRONMENT: "development",
    FORGE_FEATURE_AGENT_CODE_MODE: "false",
  }, "runtime.log")
  const runtimeOrigin = `http://127.0.0.1:${runtimePort}`
  await waitFor(`${runtimeOrigin}/health/live`)
  const runtimeReady = await json(`${runtimeOrigin}/health/ready`)
  check("native runtime ready", runtimeReady.status === 200 && runtimeReady.body.code === "READY", { body: runtimeReady.body })
  const eveHealth = await json(`${runtimeOrigin}/eve/v1/health`)
  check("native runtime /eve/v1/health", eveHealth.status === 200 && eveHealth.body.status === "ready", { body: eveHealth.body })

  const webEnv = {
    DATABASE_URL: appUrl,
    BETTER_AUTH_URL: origin,
    BETTER_AUTH_SECRET: secret(),
    FORGE_RUST_BIND: `127.0.0.1:${webPort}`,
    FORGE_ENVIRONMENT: "development",
    FORGE_APP_ORIGIN: origin,
    FORGE_AGENT_BLOB_ADAPTER: "local",
    FORGE_AGENT_ARTIFACT_DIRECTORY: join(work, "files"),
    FORGE_AGENT_ARTIFACT_SECRET: secret(),
    FORGE_MODEL_CREDENTIAL_KEK: randomBytes(32).toString("base64"),
    FORGE_RUST_AGENT_TRANSPORT: "native",
    FORGE_NATIVE_AGENT_RUNTIME_URL: runtimeOrigin,
    // The reference configuration still requires the EVE deployment, which
    // stays up until EVE conversations are imported. Nothing listens here.
    EVE_AGENT_RUNTIME_URL: "http://127.0.0.1:9",
    FORGE_AGENT_LOCAL_INGEST_SECRET: secret(),
    FORGE_AGENT_CHANNEL_SECRET: channel,
    FORGE_AGENT_CAPABILITY_SECRET: secret(),
    FORGE_AGENT_MODEL_ACCESS_SECRET: secret(),
    // Auto selection routes to a managed model, so a turn reaches the runtime
    // boundary. No provider is called: EVE's fixture model answers in phase 1,
    // and the native runtime refuses the EVE thread before any model call.
    OPENAI_API_KEY: "fixture-managed-key",
    FORGE_MANAGED_OPENAI_MODELS: "gpt-5",
  }
  // Phase 1 keeps the EVE transport. Without an EVE deployment, the runtime
  // boundary must hold readiness back rather than report READY.
  const phaseOneEnv = {
    ...webEnv,
    FORGE_RUST_AGENT_TRANSPORT: "eve",
    FORGE_NATIVE_AGENT_RUNTIME_URL: "",
  }
  const noEve = background(bin("forge-server"), [], phaseOneEnv, "web-no-eve.log")
  await waitFor(`${origin}/api/health/live`)
  const noEveReady = await json(`${origin}/api/health/ready`)
  check("EVE transport with no EVE deployment is RUNTIME_UNAVAILABLE", noEveReady.status === 503 && noEveReady.body.code === "RUNTIME_UNAVAILABLE", { body: noEveReady.body })
  await stop(noEve)

  // Phase 1 against main's own EVE runtime.
  const eveOrigin = await startEve()
  const eveRuntimeReady = await json(`${eveOrigin}/health/ready`)
  check("main's EVE runtime is ready", eveRuntimeReady.status === 200 && eveRuntimeReady.body.code === "READY", { body: eveRuntimeReady.body })
  const phaseOne = background(bin("forge-server"), [], { ...phaseOneEnv, EVE_AGENT_RUNTIME_URL: eveOrigin }, "web-phase1.log")
  await waitFor(`${origin}/api/health/live`)
  const phaseOneReady = await json(`${origin}/api/health/ready`)
  check("phase 1: Rust web on the EVE transport is READY", phaseOneReady.status === 200 && phaseOneReady.body.code === "READY", { body: phaseOneReady.body })
  const phaseOneSession = await signIn(origin, ada, seeded.workspaceId)
  const phaseOneIssues = await json(`${origin}/api/workspace/issues`, { headers: phaseOneSession.headers })
  check("phase 1: Rust serves main's issue snapshot", phaseOneIssues.status === 200 && isDeepStrictEqual(comparable(phaseOneIssues.body), comparable(mainIssues)))
  const eveThreads = await json(`${origin}/api/agent/threads`, { headers: phaseOneSession.headers })
  check("phase 1: Rust lists the EVE-era thread", eveThreads.status === 200 && JSON.stringify(eveThreads.body).includes(seeded.agentThread.id))
  const newThread = await json(`${origin}/api/agent/threads`, {
    method: "POST",
    headers: phaseOneSession.headers,
    body: JSON.stringify({ title: "Phase 1 on EVE" }),
  })
  const turn = newThread.status === 201
    ? await runTurn(origin, phaseOneSession.headers, newThread.body.id, "Summarize my workspace")
    : { status: newThread.status, events: [], text: JSON.stringify(newThread.body) }
  writeFileSync(join(work, "phase1-turn.txt"), turn.text)
  const phaseOneRun = sql(appUrl, `SELECT coalesce(string_agg(execution_kind||'|'||state, ','), '') FROM agent_runs WHERE thread_id='${newThread.body?.id ?? "00000000-0000-0000-0000-000000000000"}'`)
  check("phase 1: a new agent turn runs through main's EVE runtime", turn.status === 200 && !turn.events.includes("transport.error") && /completed/.test(phaseOneRun), {
    status: turn.status,
    events: [...new Set(turn.events)],
    run: phaseOneRun,
  })
  await stop(phaseOne)

  const web = background(bin("forge-server"), [], webEnv, "web.log")
  await waitFor(`${origin}/api/health/live`)
  const ready = await json(`${origin}/api/health/ready`)
  check("Rust web ready (config, database, receipts, forge_hosted, native runtime)", ready.status === 200 && ready.body.code === "READY", { body: ready.body })

  const session = await signIn(origin, ada, seeded.workspaceId)
  check("main's password hash signs in on Rust", session.status === 200 && session.cookie.includes("session_token"), { status: session.status })
  const { headers } = session
  const rustIssues = await json(`${origin}/api/workspace/issues`, { headers })
  const numbers = (rustIssues.body.records ?? []).map((record) => record.issue.number)
  const sameIssues =
    rustIssues.status === 200 &&
    numbers.every((n, i) => i === 0 || numbers[i - 1] <= n) &&
    isDeepStrictEqual(comparable(rustIssues.body), comparable(mainIssues))
  if (!sameIssues) writeFileSync(join(work, "issues-diff.json"), JSON.stringify({ rust: rustIssues.body, main: mainIssues }, null, 2))
  check("Rust serves the same canonical issue snapshot as main", sameIssues, {
    status: rustIssues.status,
    rust: rustIssues.body.records?.length,
    main: mainIssues.records.length,
  })
  const threads = await json(`${origin}/api/agent/threads`, { headers })
  const listed = JSON.stringify(threads.body).includes(seeded.agentThread.id)
  check("Rust lists the EVE-era agent thread", threads.status === 200 && listed, { status: threads.status })
  // Phase 2 (native) must fail closed on EVE conversations until they are imported.
  const runsBefore = sql(appUrl, `SELECT count(*) FROM agent_runs WHERE thread_id='${seeded.agentThread.id}'`)
  const journalBefore = snapshot(runtimeUrl, ["forge_runtime"])
  const refused = await runTurn(origin, headers, seeded.agentThread.id, "Continue this conversation")
  writeFileSync(join(work, "native-eve-turn.txt"), refused.text)
  const runsAfter = sql(appUrl, `SELECT count(*) FROM agent_runs WHERE thread_id='${seeded.agentThread.id}' AND state <> 'failed'`)
  // The runtime refuses the EVE cursor ("needs migration"). The coordinator
  // sees a broken stream, retries once, then fails the run generically, so
  // the refusal text does not reach the client.
  check(
    "native transport refuses to continue an EVE thread",
    refused.status === 200 &&
      refused.events.at(-1) === "run.failed" &&
      !refused.events.some((event) => event.startsWith("assistant.") || event === "run.usage"),
    { status: refused.status, events: [...new Set(refused.events)] }
  )
  check(
    "the refusal leaves no live run and writes no runtime checkpoint",
    Number(runsAfter) === Number(runsBefore) && changed(journalBefore, snapshot(runtimeUrl, ["forge_runtime"])).length === 0,
    { runsBefore, runsAfter }
  )
  const eveThread = sql(appUrl, `SELECT runtime_kind||'|'||runtime_session_id FROM agent_threads WHERE id='${seeded.agentThread.id}'`)
  check("EVE thread left untouched for the later import", eveThread === `eve|${seeded.agentThread.runtimeSessionId}`)

  // A write during the cutover window, to prove the rollback keeps it.
  const created = await json(`${origin}/api/workspace/issues`, {
    method: "POST",
    headers,
    body: JSON.stringify({
      workspaceId: rustIssues.body.workspaceId,
      sessionId: rustIssues.body.sessionId,
      teamId: seeded.teams[0].id,
      commandKey: crypto.randomUUID(),
      draft: { ...seeded.blankDraft, title: "Created on Rust during cutover" },
    }),
  })
  check("Rust accepts a write after cutover", created.status === 200 && created.body.issue?.title === "Created on Rust during cutover", {
    status: created.status,
    ...(created.status !== 200 && { body: created.body }),
  })

  // 7. Application rollback: Rust stops; main reads everything, Rust's write included.
  await stop(web)
  await stop(runtime)
  const rolledBack = app(mainApp, "issues", appUrl, seeded.workspaceId, ada.id, ada.session)
  const titles = rolledBack.records.map((record) => record.issue.title)
  check(
    "after rollback main reads seeded and Rust-written issues",
    rolledBack.records.length === seeded.issues.length + 1 && titles.includes("Created on Rust during cutover"),
    { records: rolledBack.records.length }
  )
  const beforeDrop = snapshot(appUrl, ["public", "drizzle"])
  sql(appUrl, "DROP SCHEMA forge_hosted CASCADE")
  check("dropping forge_hosted leaves public data intact", changed(beforeDrop, snapshot(appUrl, ["public", "drizzle"])).length === 0)

  // 8. Restore rollback: the pre-cutover backups come back exactly.
  for (const name of ["forge_app_restored", "forge_runtime_restored"]) sql(`${server}/postgres`, `CREATE DATABASE ${name}`)
  must("pg_restore", ["--no-owner", "--exit-on-error", "-d", `${server}/forge_app_restored`, appDump])
  must("pg_restore", ["--no-owner", "--exit-on-error", "-d", `${server}/forge_runtime_restored`, runtimeDump])
  const restored = snapshot(`${server}/forge_app_restored`, ["public", "drizzle"])
  check("restored app database equals the pre-cutover snapshot", changed(before, restored).length === 0, { changed: changed(before, restored) })
  const restoredSchemas = sql(`${server}/forge_app_restored`, "SELECT count(*) FROM pg_namespace WHERE nspname='forge_hosted'")
  check("restored app database has no forge_hosted schema", restoredSchemas === "0")
  const restoredMain = app(mainApp, "schema", `${server}/forge_app_restored`)
  check("main accepts the restored database", restoredMain.ready && restoredMain.manifest === mainEntries.length, restoredMain)
  check("identity guards unchanged by cutover and restore", Number(sql(`${server}/forge_app_restored`, "SELECT count(*) FROM pg_trigger WHERE tgname='forge_immutable_identity' AND NOT tgisinternal")) === guards, { guards })
}

let failed = false
try {
  await rehearse()
} catch (error) {
  failed = true
  check("rehearsal completed", false, { note: String(error.message ?? error).slice(0, 2000) })
} finally {
  for (const child of children) await stop(child)
  if (data && existsSync(join(data, "postmaster.pid")))
    execFileSync("pg_ctl", ["-D", data, "-m", "fast", "-w", "stop"], { env: baseEnv, stdio: "ignore" })
  rmSync(join(work, "postgres"), { recursive: true, force: true })
  rmSync(join(mainApp, helper), { force: true })
  report.finished = new Date().toISOString()
  report.passed = report.checks.filter((c) => c.ok).length
  report.failed = report.checks.filter((c) => !c.ok).length
  writeFileSync(reportPath, JSON.stringify(report, null, 2) + "\n")
  console.log(`${report.passed} passed, ${report.failed} failed. Report: ${reportPath}`)
  process.exitCode = failed || report.failed ? 1 : 0
}
