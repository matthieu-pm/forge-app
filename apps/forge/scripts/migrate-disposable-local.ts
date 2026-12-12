/**
 * Apply the checked-in migration history to a database the reference runner
 * created for its current run, through the same guarded serialized migrator
 * the isolated targets use. Only `scripts/test-neon-guarded-postgres.py` and
 * `scripts/test-reference-postgres.py` run it.
 *
 * Usage: bun scripts/migrate-disposable-local.ts <loopback-postgresql-url>
 */
import { fileURLToPath } from "node:url"
import { readMigrationFiles } from "drizzle-orm/migrator"
import { Client } from "pg"
import {
  assertMigrationTarget,
  runSerializedMigrations,
} from "./lib/serialized-migrations"
import type { DisposableLocalTarget } from "./lib/serialized-migrations"

const connection = process.argv[2] ?? ""
const url = new URL(connection)
const target: DisposableLocalTarget = {
  environment: "disposable-local",
  branchId: null,
  host: url.hostname,
  database: decodeURIComponent(url.pathname.slice(1)),
}
assertMigrationTarget(connection, target)
const client = new Client({ connectionString: connection })
await client.connect()
try {
  const result = await runSerializedMigrations(
    client,
    readMigrationFiles({
      migrationsFolder: fileURLToPath(new URL("../drizzle", import.meta.url)),
    }),
    target
  )
  console.log(
    `Applied ${result.applied} of ${result.total} migrations to ${target.database}.`
  )
} finally {
  await client.end()
}
