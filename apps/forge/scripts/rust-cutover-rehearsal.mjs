/**
 * Milestone 5 cutover rehearsal helper. `scripts/rehearse-rust-cutover.mjs`
 * runs it with Bun from an app checkout: this branch's `apps/forge`, or a
 * detached copy of `main` with this file copied in. Every import then resolves
 * that checkout's own application code, so "main" steps run main's code.
 *
 * Loopback PostgreSQL only. The connection must be `127.0.0.1`; nothing here
 * reads `.env` files, provider keys or any registered Neon target.
 *
 *   bun scripts/rust-cutover-rehearsal.mjs migrate <url>
 *   bun scripts/rust-cutover-rehearsal.mjs seed <url>
 *   bun scripts/rust-cutover-rehearsal.mjs issues <url> <workspace> <user> <session>
 *   bun scripts/rust-cutover-rehearsal.mjs schema <url>
 */
import { randomBytes, randomUUID, scryptSync } from "node:crypto"
import { connect } from "node:net"
import { fileURLToPath } from "node:url"
import pg from "pg"

const [command, url, ...rest] = process.argv.slice(2)
if (!url) throw new Error("A loopback PostgreSQL URL is required.")
const target = new URL(url)
if (target.hostname !== "127.0.0.1" || target.password)
  throw new Error("The rehearsal only uses a passwordless loopback cluster.")

const print = (value) =>
  process.stdout.write(JSON.stringify(value) + "\n")

/** The unchanged Neon driver reaches loopback PostgreSQL through this bridge. */
async function bridgeNeonDriver() {
  const { neonConfig } = await import("@neondatabase/serverless")
  const bridge = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    fetch(request, server) {
      if (server.upgrade(request, { data: { pending: [] } })) return
      return new Response(null, { status: 404 })
    },
    websocket: {
      open(ws) {
        const socket = connect({
          host: "127.0.0.1",
          port: Number(target.port),
        })
        socket.on("connect", () => {
          ws.data.socket = socket
          for (const chunk of ws.data.pending) socket.write(chunk)
          ws.data.pending = []
        })
        socket.on("data", (data) => ws.send(data))
        socket.on("error", () => ws.close())
        socket.on("close", () => ws.close())
      },
      message(ws, message) {
        const chunk = Buffer.from(message)
        if (ws.data.socket) ws.data.socket.write(chunk)
        else ws.data.pending.push(chunk)
      },
      close(ws) {
        ws.data.socket?.destroy()
      },
    },
  })
  neonConfig.webSocketConstructor = WebSocket
  neonConfig.useSecureWebSocket = false
  neonConfig.pipelineConnect = false
  neonConfig.wsProxy = () => `127.0.0.1:${bridge.port}`
  Object.assign(process.env, {
    DATABASE_URL: url,
    NODE_ENV: "development",
    FORGE_ENVIRONMENT: "development",
    BETTER_AUTH_URL: "http://localhost:3000",
    BETTER_AUTH_SECRET: randomBytes(32).toString("hex"),
  })
  return bridge
}

/** Drizzle's migrator writes the same `drizzle.__drizzle_migrations` receipts
 * (file hash, folder timestamp) as the guarded release migrator. */
async function migrate() {
  const { drizzle } = await import("drizzle-orm/node-postgres")
  const { migrate } = await import("drizzle-orm/node-postgres/migrator")
  const client = new pg.Client({ connectionString: url })
  await client.connect()
  try {
    await migrate(drizzle(client), {
      migrationsFolder: fileURLToPath(new URL("../drizzle", import.meta.url)),
    })
    const receipts = await client.query(
      "SELECT hash,created_at FROM drizzle.__drizzle_migrations ORDER BY created_at,id"
    )
    print({ receipts: receipts.rowCount })
  } finally {
    await client.end()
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

/** Identities go in with SQL, as the reference acceptance suites do. Teams,
 * issues and comments go through the checkout's own application commands. */
async function seed() {
  const bridge = await bridgeNeonDriver()
  const sql = new pg.Client({ connectionString: url })
  await sql.connect()
  try {
    const workspaceId = "m5-rehearsal"
    const people = [
      ["Ada Rehearsal", "ada@rehearsal.forge.test", "rehearsal-password-ada"],
      [
        "Grace Rehearsal",
        "grace@rehearsal.forge.test",
        "rehearsal-password-grace",
      ],
    ]
    await sql.query(
      "INSERT INTO organization(id,name,slug) VALUES($1,'Rehearsal Workspace',$1)",
      [workspaceId]
    )
    const users = []
    const actors = []
    for (const [index, [name, email, password]] of people.entries()) {
      const id = randomUUID(),
        session = randomUUID()
      await sql.query(
        'INSERT INTO "user"(id,name,email,email_verified) VALUES($1,$2,$3,true)',
        [id, name, email]
      )
      await sql.query(
        "INSERT INTO account(id,account_id,provider_id,user_id,password) VALUES($1,$2,'credential',$2,$3)",
        [randomUUID(), id, passwordHash(password)]
      )
      await sql.query(
        "INSERT INTO member(id,organization_id,user_id,role) VALUES($1,$2,$3,$4)",
        [randomUUID(), workspaceId, id, index === 0 ? "owner" : "member"]
      )
      await sql.query(
        "INSERT INTO session(id,token,user_id,active_organization_id,expires_at) VALUES($1,$1,$2,$3,now()+interval '1 day')",
        [session, id, workspaceId]
      )
      users.push({ id, email, password, session })
      actors.push({
        workspaceId,
        userId: id,
        workspaceRole: index === 0 ? "owner" : "member",
        authentication: { kind: "session", sessionId: session },
        scopes: null,
      })
    }

    const { createTeam } = await import("../src/application/teams/teams.server")
    const { createCanonicalIssue } =
      await import("../src/application/issues/issues.server")
    const { commandIssueComment } =
      await import("../src/application/issues/issue-comments.server")
    const { blankIssueDraft } = await import("../src/lib/issue-record-contract")

    const teams = []
    for (const [name, identifier] of [
      ["Platform", "PLT"],
      ["Design", "DSN"],
    ]) {
      const created = await createTeam(actors[0], {
        name,
        identifier,
        icon: { kind: "icon", value: "LayersIcon", color: "#818cf8" },
        timezone: "Europe/Paris",
      })
      if (!created.ok) throw new Error(`createTeam failed: ${created.code}`)
      teams.push({ id: created.team.id, identifier })
    }
    const titles = [
      "Ship the Rust cutover runbook",
      "Rehearse public schema migrations",
      "Verify forge_hosted on a copy",
      "Check runtime journal version 8",
      "Review desktop update feed",
      "Plan Electron client transition",
    ]
    const issues = []
    for (const [index, title] of titles.entries()) {
      const teamId = teams[index % 2].id
      const created = await createCanonicalIssue(actors[index % 2], {
        teamId,
        commandKey: randomUUID(),
        draft: { ...blankIssueDraft("todo"), title },
      })
      issues.push({ id: created.issue.id, teamId, title })
    }
    const comments = []
    for (const [index, issue] of issues.slice(0, 3).entries()) {
      const commentId = randomUUID()
      await commandIssueComment(actors[(index + 1) % 2], {
        commandKey: randomUUID(),
        teamId: issue.teamId,
        issueId: issue.id,
        commentId,
        action: "create",
        expectedVersion: 0,
        parentId: "",
        document: {
          type: "doc",
          content: [
            {
              type: "paragraph",
              content: [{ type: "text", text: `Rehearsal note ${index + 1}` }],
            },
          ],
        },
      })
      comments.push(commentId)
    }

    // The EVE runtime is not part of this rehearsal, so the thread an EVE run
    // would leave behind is written directly: an EVE session and one
    // completed run, as the reference coordinator records them.
    const thread = randomUUID()
    const eveSession = `eve-session-${randomUUID()}`
    await sql.query(
      "INSERT INTO agent_threads(id,workspace_id,created_by_user_id,title,runtime_kind,runtime_session_id) VALUES($1,$2,$3,'Rehearsal EVE thread','eve',$4)",
      [thread, workspaceId, users[0].id, eveSession]
    )
    await sql.query(
      "INSERT INTO agent_runs(id,thread_id,initiated_by_user_id,state,execution_kind,requested_selection,runtime_run_id,started_at,completed_at) VALUES($1,$2,$3,'completed','forge-native','{\"mode\":\"auto\"}'::jsonb,$4,now()-interval '1 minute',now())",
      [randomUUID(), thread, users[0].id, `eve-run-${randomUUID()}`]
    )
    print({
      workspaceId,
      users,
      teams,
      issues,
      comments,
      agentThread: { id: thread, runtimeSessionId: eveSession },
      blankDraft: blankIssueDraft("todo"),
    })
  } finally {
    await sql.end()
    const { databaseClient } = await import("../src/db")
    await databaseClient.end()
    bridge.stop(true)
  }
}

/** The checkout's own canonical issue read, as its server would serve it. */
async function issues() {
  const [workspaceId, userId, sessionId] = rest
  const bridge = await bridgeNeonDriver()
  try {
    const { readCanonicalIssues } =
      await import("../src/application/issues/issues.server")
    const snapshot = await readCanonicalIssues(
      {
        workspaceId,
        userId,
        workspaceRole: "owner",
        authentication: { kind: "session", sessionId },
        scopes: null,
      },
      false
    )
    print(snapshot)
  } finally {
    const { databaseClient } = await import("../src/db")
    await databaseClient.end()
    bridge.stop(true)
  }
}

/** This checkout's readiness receipt check and production preflight, with a
 * loopback `pg` connector in place of the Neon HTTP driver. */
async function schema() {
  const { schemaIsReady } =
    await import("../src/application/operations/readiness-schema")
  const { verifyProductionSchema } = await import("./lib/production-schema")
  const manifest = (
    await import("../src/application/operations/migrations.generated.json")
  ).default
  const client = new pg.Client({ connectionString: url })
  await client.connect()
  try {
    const sql = {
      query: (text, values) =>
        client.query(text, values),
    }
    const ready = await schemaIsReady(sql)
    const preflight = await verifyProductionSchema(
      { VERCEL_ENV: "production", DATABASE_URL: url },
      () => sql
    ).then(
      () => "verified",
      (error) => error.message
    )
    print({ manifest: manifest.length, ready, preflight })
  } finally {
    await client.end()
  }
}

const commands = {
  migrate,
  seed,
  issues,
  schema,
}
const run = commands[command]
if (!run) throw new Error("Use migrate, seed, issues or schema.")
await run()
