import { neonConfig } from "@neondatabase/serverless"
import { DATABASE_TARGETS } from "./database-targets"
import {
  MigrationSafetyError,
  assertMigrationTarget,
  disposableLocalRun,
  isLoopbackHost,
} from "./serialized-migrations"
import type {
  DisposableLocalTarget,
  GuardedTarget,
  MigrationTarget,
} from "./serialized-migrations"

export type IsolatedClient = {
  query: (
    sql: string,
    values?: Array<unknown>
  ) => Promise<{ rows: Array<Record<string, unknown>> }>
}

/** Set by the reference runner to its loopback Neon WebSocket proxy. */
export const DISPOSABLE_LOCAL_PROXY_VARIABLE =
  "FORGE_DISPOSABLE_LOCAL_NEON_PROXY"

type StagingTargetName = MigrationTarget["environment"] &
  keyof typeof DATABASE_TARGETS

function connectsToLoopback(connection: string | undefined) {
  try {
    return !!connection && isLoopbackHost(new URL(connection).hostname)
  } catch {
    return false
  }
}

function disposableLocalTarget(connection: string): DisposableLocalTarget {
  const url = new URL(connection)
  return {
    environment: "disposable-local",
    branchId: null,
    host: url.hostname,
    database: decodeURIComponent(url.pathname.slice(1)),
  }
}

/** Route this process's Neon driver through the runner's loopback proxy. */
function useDisposableLocalProxy() {
  const proxy = process.env[DISPOSABLE_LOCAL_PROXY_VARIABLE] ?? ""
  const match = /^(127\.0\.0\.1|\[::1\]):(\d+)$/.exec(proxy)
  if (!match)
    throw new MigrationSafetyError(
      `Disposable local targets require a loopback ${DISPOSABLE_LOCAL_PROXY_VARIABLE}.`
    )
  neonConfig.wsProxy = (host, port) => `${proxy}/v1?address=${host}:${port}`
  neonConfig.useSecureWebSocket = false
  neonConfig.pipelineTLS = false
  neonConfig.pipelineConnect = false
}

/**
 * The checked-in staging-derived target, or a disposable local one when the
 * connection is on loopback. A local target is validated before it is
 * returned and routes the Neon driver through the runner's local proxy.
 * Anything else gets the staging target, so `assertMigrationTarget` rejects it
 * exactly as before.
 */
export function isolatedTestTarget<TEnvironment extends StagingTargetName>(
  environment: TEnvironment,
  connection: string | undefined
): GuardedTarget {
  if (!connectsToLoopback(connection))
    return { environment, ...DATABASE_TARGETS[environment] }
  const target = disposableLocalTarget(connection!)
  assertMigrationTarget(connection!, target)
  useDisposableLocalProxy()
  return target
}

/** Validate before constructing a client. Self-reported host/branch env vars are not authority. */
export function assertIsolatedTestConnection(connection: string) {
  const target = isolatedTestTarget("staging", connection)
  assertMigrationTarget(connection, target)
  return target
}

/**
 * This must succeed before any fixture write, including teardown. Without a
 * target it expects staging, or, only when the runner opted in, a disposable
 * local database that the server itself reports on loopback.
 */
export async function verifyIsolatedTestIdentity(
  client: IsolatedClient,
  target?: GuardedTarget
) {
  target ??= await defaultIsolatedTestTarget(client)
  if (target.environment === "disposable-local")
    return verifyDisposableLocalIdentity(client, target)
  // Keep caller-supplied identity subject to the checked-in allowlist too.
  if (
    target.environment !== "staging" ||
    target.branchId !== DATABASE_TARGETS.staging.branchId ||
    target.database !== DATABASE_TARGETS.staging.database ||
    target.host !== DATABASE_TARGETS.staging.host
  )
    throw new Error("An approved staging identity is required.")
  const result = await client.query(
    "SELECT current_database() AS database,current_setting('neon.branch_id',true) AS branch"
  )
  if (
    result.rows[0]?.database !== target.database ||
    result.rows[0]?.branch !== target.branchId
  )
    throw new Error(
      "Database identity does not match the isolated test target."
    )
}

const LOOPBACK_ADDRESSES = new Set(["127.0.0.1", "::1"])

/**
 * Staging, or, only when the runner opted in, a disposable local database the
 * server itself reports on loopback. Callers still verify the identity.
 */
export async function defaultIsolatedTestTarget(
  client: IsolatedClient
): Promise<GuardedTarget> {
  return (
    (disposableLocalRun() && (await reportedDisposableLocalTarget(client))) || {
      environment: "staging" as const,
      ...DATABASE_TARGETS.staging,
    }
  )
}

/** A local candidate only if the server reports loopback and no Neon branch. */
async function reportedDisposableLocalTarget(
  client: IsolatedClient
): Promise<GuardedTarget | undefined> {
  const reported = (
    await client.query(
      "SELECT current_database() AS database,current_setting('neon.branch_id',true) AS branch,host(inet_server_addr()) AS address"
    )
  ).rows[0]
  if (
    reported?.branch !== null ||
    !LOOPBACK_ADDRESSES.has(String(reported?.address))
  )
    return undefined
  return {
    environment: "disposable-local",
    branchId: null,
    host: reported.address === "::1" ? "[::1]" : "127.0.0.1",
    database: String(reported.database),
  }
}

async function verifyDisposableLocalIdentity(
  client: IsolatedClient,
  target: DisposableLocalTarget
) {
  // Re-check the name, host and opt-in, then the runner's database comment.
  assertMigrationTarget(
    `postgresql://${target.host}:1/${encodeURIComponent(target.database)}`,
    target
  )
  const result = await client.query(
    "SELECT current_database() AS database,current_setting('neon.branch_id',true) AS branch,host(inet_server_addr()) AS address,shobj_description(oid,'pg_database') AS marker FROM pg_database WHERE datname=current_database()"
  )
  if (
    result.rows[0]?.database !== target.database ||
    result.rows[0]?.branch !== null ||
    !LOOPBACK_ADDRESSES.has(String(result.rows[0]?.address)) ||
    result.rows[0]?.marker !== `forge-disposable-local:${disposableLocalRun()}`
  )
    throw new Error(
      "Database identity does not match the disposable local test target."
    )
}
