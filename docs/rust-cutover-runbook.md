# Rust cutover runbook

How to move production from main's TypeScript app to the Rust server, and how
to go back. **Nothing in this runbook has run against production.** Every step
was rehearsed on a disposable loopback cluster with
`node scripts/rehearse-rust-cutover.mjs` (33 of 33 checks, see "Migration
rehearsal" under Milestone 5 in [rust-rewrite.md](rust-rewrite.md)).

Marks used below:

- **[AUTH]**: needs its own explicit authorization from the owner before it
  runs. Approval of one [AUTH] step never covers another one.
- **[SIGN-OFF]**: depends on a decision in "Decisions" that is still open.
- Unmarked steps are read-only or touch only disposable resources.

## Decisions that need sign-off

None of these is decided. The recommendation is what the rehearsal supports.

| # | Decision | Recommendation |
| --- | --- | --- |
| D1 | Where the Rust web server and the native runtime run. The TS app is on Vercel; `forge-server` is a long-running axum binary that also proxies WebSocket upgrades. | A container host with health checks on `/api/health/ready`, at least two instances, in the same region as Neon (`eu-west-2`). |
| D2 | How traffic moves from TS to Rust on `app.forgenow.tech`. | A reverse proxy or edge rewrite that flips in seconds and flips back the same way. Not a DNS change, whose TTL makes rollback slow. |
| D3 | Live switch or maintenance window. | Live switch. Both apps run on the same schema at once (rehearsed: each reads the other's writes). Only background jobs must run on exactly one side (phase 3). |
| D4 | Agent transport. The native runtime refuses EVE sessions, and the EVE import is still being built (session 5b). | Agent phase 1 (phase 3 here) uses `FORGE_RUST_AGENT_TRANSPORT=eve` against the existing EVE deployment. Agent phase 2, the native switch, is phase 5: separately authorized, after the import has proven what phase 5 lists. |
| D5 | Migration policy on main. Main's migrator refuses a journal with rows it does not have, so once 0079/0080 are in production, main cannot migrate until it carries them. | Merge the two migration files (and only them) into main before phase 1, and freeze new migrations on main until TS is retired. |
| D6 | Desktop signing and release. | Developer ID identity of the Electron team, notarization credentials, a production updater keypair and CI changes, all per the 4e list. Each is its own [AUTH]. |
| D7 | When to stop publishing the Electron Squirrel `zip`. | Keep publishing it until the Electron fleet is gone. Dropping it needs the four-artifact rule relaxed; decide later, separately. |
| D8 | Where cutover backups live and for how long. They hold user data. | Neon branch plus an encrypted `pg_dump` in a private bucket, kept until TS is retired and 30 days after. |
| D9 | When TS is retired (phase 6). | After two weeks on Rust with no rollback trigger, and after D5's freeze is lifted. |

## Prerequisites

1. The rewrite branch is merged and its full gate (`bun run rewrite:verify`)
   passes on the exact revision being deployed.
2. The rehearsal passes on that revision against the current main:
   `node scripts/rehearse-rust-cutover.mjs --main <main checkout>`.
3. Rust's configuration check passes with the production variable names (not
   values) in a private shell: `bun scripts/check-service-configuration.ts app`.
   The Rust host needs the same secrets as TS. In particular:
   - `BETTER_AUTH_SECRET` must be the TS value. Sessions then survive the
     switch; a new value signs everyone out.
   - `EVE_AGENT_RUNTIME_URL` and `FORGE_AGENT_LOCAL_INGEST_SECRET` are
     required even under the native transport.
   - `FORGE_ENVIRONMENT=production`, the pooled `DATABASE_URL`, storage, mail,
     billing, model-provider and channel secrets, and the KEK, as TS has them.
4. A rehearsal on a fresh Neon branch of production **[AUTH]**. Same script
   steps, but on a copy of real data, to measure `pg_dump` and migration time.
   The local rehearsal used a small synthetic data set, so these timings are
   unknown. The branch is a new entry in `database-targets.ts` with an
   expiry, as earlier releases did.
5. Owners on call for the whole window: database, web, desktop release.
6. Live-provider qualification on staging (below), each suite under its own
   authorization.

## Live-provider qualification on staging

Twelve reference tests need real staging accounts and stayed skipped in
milestone 5. Skipped is not passed. Run them against the Rust deployment's
staging configuration before phase 3. Each line needs separate authorization
**[AUTH]**, and every credential comes from the secret store, never a file in
the repository.

| Suite | Tests | Needs |
| --- | --- | --- |
| `scripts/lib/staging-providers.integration.test.tsx` | 4 | `FORGE_STAGING_PROVIDER_TEST_ENV`: a JSON file with the registered staging credentials. Their SHA-256 digests must match `staging-credentials.ts`. `OPENAI_API_KEY` drives one small response through the authenticated managed model proxy. `RESEND_API_KEY` sends synthetic mail only to Resend's test destination. `POLAR_ACCESS_TOKEN` reads only the registered Polar sandbox organization. `FORGE_GOOGLE_MEET_CLIENT_ID` and `FORGE_GOOGLE_MEET_CLIENT_SECRET` build Google authorization with the exact staging callback. `FORGE_ZOOM_CLIENT_ID` and `FORGE_ZOOM_CLIENT_SECRET` are digest-checked too. |
| `vercel-artifact-blob-store.integration` | 1 | `FORGE_STAGING_BLOB_TEST_TOKEN`: a read-write token for the staging private Blob store `store_HCogFKvO1n2cbJw7`. |
| `private-files.acceptance` | 7 | The same Blob token, `FORGE_FILE_STORAGE_TEST_DATABASE_FILE` for the staging `forge_file_storage_acceptance_v2` database, `FORGE_FILE_STORAGE_TEST_MANIFEST`, and two runs: `FORGE_FILE_STORAGE_TEST_PHASE=writer`, then `reader`. |

Vercel Blob qualification for Rust: the Blob suites above exercise the
reference adapter. The Rust file adapter has no live run yet. With the same
staging token **[AUTH]**, deploy Rust to staging, upload, download and delete
a private file through the Rust routes, and confirm the object appears in and
leaves `store_HCogFKvO1n2cbJw7`. Never use a production Blob token for this.

The recovery journal's S3 protocol use (conditional writes, listing, signed
records) is qualified locally against MinIO; see "Recovery journal on MinIO"
under Milestone 5 in [rust-rewrite.md](rust-rewrite.md). The production R2
bucket and its credentials are not exercised by that run.

## Backups

Two separate units, taken before phase 1 and again just before phase 3:

1. **App database (public, `drizzle` and `forge_hosted` together).** They live
   in the same database and must be restored together: `forge_hosted` rows
   reference public tenants. Take a Neon branch (instant, point-in-time) and a
   `pg_dump -Fc` of the whole database **[AUTH]**. Before phase 5 there is no
   `forge_hosted` schema yet; the dump still covers public and `drizzle`.
2. **Agent runtime database (journal versions 1 to 8).** It is a separate
   database (`FORGE_RUST_RUNTIME_DATABASE_URL`) and is backed up on its own
   schedule with its own `pg_dump -Fc` **[AUTH]**. Restoring it never touches
   the app database, and the reverse.

Record for each backup: time, Neon LSN or branch ID, file checksum, row
counts of the tables the rehearsal snapshots. Restore each dump once into a
scratch database and compare counts before relying on it. The rehearsal did
exactly this (step 12).

## Order of operations

### Phase 0: freeze and preflight

1. Announce the window. Freeze deploys of main and of the rewrite.
2. Confirm D1 to D5 and D8 are signed off.
3. Take both backups.
4. Read-only preflight on production: the migration journal has exactly main's
   79 receipts (`select count(*) from drizzle.__drizzle_migrations`), and
   `forge-production-schema` reports `BLOCKED` for 0079/0080 as it should
   **[AUTH]** (read-only, but it connects to production).

### Phase 1: expand the schema (0079, 0080)

Both migrations are expand-only. 0079 relaxes a check on
`thread_model_preferences` (auto mode may keep a preferred connection). 0080
adds the `tar.gz` artifact kind and `updater_signature`. Main's code still
works on the expanded schema: its readiness, preflight and issue reads passed
in the rehearsal.

1. Main carries 0079/0080 per D5 **[SIGN-OFF]**.
2. Run the guarded migrator from a clean checkout of the approved revision
   **[AUTH]**:

   ```sh
   cd apps/forge
   FORGE_MIGRATION_ENVIRONMENT=production \
   FORGE_MIGRATION_BRANCH_ID=<production branch> \
   FORGE_MIGRATION_HOST=<direct host> \
   FORGE_MIGRATION_DATABASE=neondb \
   FORGE_MIGRATION_SOURCE_REVISION=<approved sha> \
   FORGE_MIGRATION_EXPECTED_COUNT=79 \
   FORGE_MIGRATION_EXPECTED_HASH=<hash of receipt 79> \
   DATABASE_URL_UNPOOLED=<direct url, from the secret store> \
   bun run db:migrate
   ```

3. Verify: 81 receipts, `forge-production-schema` exits 0, TS
   `/api/health/ready` still `READY`.

TS keeps serving all traffic. Phase 1 can sit for days.

### Phase 2: deploy Rust beside TS, no traffic

1. Deploy `forge-server` on the D1 host with production configuration
   **[AUTH]**, `FORGE_RUST_AGENT_TRANSPORT=eve`. Do not enable any cron or
   job trigger on it yet.
2. `/api/health/live` returns 200 and `/api/health/ready` returns `READY`.
   `RUNTIME_UNAVAILABLE` means it cannot reach the EVE runtime; fix that
   before going on.
3. Smoke test on the Rust host's private URL with an internal account: sign
   in, list issues, open one, post a comment, change the status of an issue
   that has comments, open a document, download a file, start an agent run.
   Compare the issue list with TS for the same user. Pages must render styled
   from the deployed `dist/spa` build, not a dev server; milestone 5 found an
   unstyled production build that the dev server hid.

### Phase 3: switch traffic (agent phase 1, EVE transport)

1. Take the second pair of backups.
2. Flip the traffic switch (D2) **[AUTH]** **[SIGN-OFF]**.
3. Move scheduled work in one step, so nothing runs twice and nothing stops:
   - Vercel crons in `apps/forge/vite.config.ts` (`sla-jobs`,
     `operations-monitor`, `loops`) are gated by `FORGE_SLA_JOBS_ENABLED`,
     `FORGE_OPERATIONS_MONITOR_ENABLED` and `FORGE_LOOPS_ENABLED`. Turn them
     off on TS and redeploy TS **[AUTH]**.
   - The Cloudflare `loop-scheduler-trigger` and the GitHub workflows
     `inbox-delivery.yml` and `issue-retention.yml` call
     `https://app.forgenow.tech/api/internal/...`. They follow the switch on
     their own, because Rust serves the same routes with the same secrets.
     Check each one's next run lands on Rust.
   - Start the Rust job runners (`forge-jobs`, `forge-loops`,
     `forge-retention`) or their triggers on the D1 host **[AUTH]**.
4. Watch for 30 minutes (see Monitoring). Keep TS deployed and warm.

### Phase 4: desktop, Electron to Tauri

The update feeds are served by Rust from phase 3. The Electron Squirrel feed
`/api/desktop/updates/darwin/{arch}` keeps working unchanged and stays up for
as long as any Electron client exists. The Tauri feed is
`/api/desktop/updates/tauri/darwin/{arch}/{current_version}`.

1. Signing identity, notarization, updater keypair and CI changes per D6
   **[AUTH]** each.
2. Build the bridge release: the first Tauri build, with the Electron team's
   Developer ID and bundle identifier, so Squirrel.Mac accepts it. It
   publishes the Squirrel `zip` and both `tar.gz` bundles.
3. Upload and promote through the existing operator flow **[AUTH]**. Electron
   clients update through the zip and come back as Tauri clients on the Tauri
   feed.
4. Watch adoption and crash reports. Later releases keep the zip (D7).

### Phase 5: agent phase 2, the native runtime (separately authorized)

Agent work runs in two phases. **Agent phase 1** is phase 3 above: Rust serves
traffic with `FORGE_RUST_AGENT_TRANSPORT=eve`, against the existing EVE
deployment, so every conversation keeps working. **Agent phase 2** moves agent
work to the native runtime. It is its own change, with its own window and its
own authorization **[AUTH]**, and it does not start until the EVE conversation
import (session 5b) has proven everything listed under "Import must prove". Until
then the native transport refuses EVE conversations: the rehearsal shows the
refusal starts no run and writes no runtime checkpoint.

Steps, in order. Each is its own **[AUTH]**:

1. `forge-hosted migrate`, then `forge-hosted verify`, on the app database.
   Take the app backup first. Idempotent in the rehearsal.
2. Create the runtime database and run `forge-agent-runtime migrate` (journal
   versions 1 to 8). Take the runtime backup right after. Deploy the runtime;
   its `/health/ready` and `/eve/v1/health` must report ready.
3. Run the EVE import (5b) against production, first as a dry run, then for
   real, as its rehearsal prescribes.
4. Switch to `FORGE_RUST_AGENT_TRANSPORT=native` with
   `FORGE_NATIVE_AGENT_RUNTIME_URL`. Web readiness then checks the native
   runtime instead of EVE, and also checks `forge_hosted`.
5. Keep the EVE deployment running, read-only for agent traffic, until the
   rollback window ends. It is the rollback target.

Import must prove, on a disposable copy and then on a Neon branch of
production **[AUTH]**, before step 3 is authorized:

- **Dry-run counts.** A dry run that writes nothing reports, per workspace:
  EVE threads, messages, runs, tool calls and attachments found; how many
  will import; and each one it will skip, with the reason. The real run's
  counts must equal the dry run's.
- **Parity checks.** For every imported conversation, the native runtime's
  transcript equals what EVE serves: message order, roles, text, tool calls
  and results, attachments and run outcomes. Thread metadata (title, owner,
  workspace, timestamps) is unchanged, and the thread's `runtime_kind` and
  session id point at the native journal. A continued conversation on native
  sees the imported history. Spot checks are not enough; the check covers
  every imported thread and reports mismatches by id.
- **Idempotency and resumption.** Rerunning the import changes nothing.
  Stopping it mid-run and restarting finishes the rest without duplicates.
- **Isolation.** EVE's own data is only read. The import touches only the
  threads it imports, and a refused or skipped thread stays on EVE and still
  works under phase 1.
- **Rollback.** A rehearsed path back to phase 1: switch the transport to
  `eve`, and every imported thread works on EVE again with no data lost,
  including messages written on native after the import (or a documented,
  signed-off rule for those). The runtime database restores from its own
  backup without touching the app database. If the import changed
  `agent_threads`, the reverse mapping is tested too.
- **Timing.** Duration and load on a production-sized copy, so the window can
  be sized.

Rollback from agent phase 2: set `FORGE_RUST_AGENT_TRANSPORT=eve` **[AUTH]**
and run the import's rollback; then step 2 of "Rollback" below.

### Phase 6: retire TS

After D9. Remove the TS deployment and its crons, lift the migration freeze on
main (or retire main's app code), and keep the backups for the D8 period
**[AUTH]**.

## Monitoring during cutover

Watch these from phase 3 until at least 24 hours after:

- `/api/health/ready` on every Rust instance: `READY`. Any other code is the
  first thing to read (`DATABASE_UNAVAILABLE`, `SCHEMA_NOT_READY`,
  `RUNTIME_UNAVAILABLE`, `STORAGE_UNAVAILABLE`).
- The operations monitor (`/api/internal/operations-monitor`) and its alerts,
  as in [operations/readiness-and-alerts.md](operations/readiness-and-alerts.md).
- 5xx rate and p95 latency per route group, compared with TS's baseline from
  the week before.
- Sign-in failures and sudden session loss. A spike means `BETTER_AUTH_SECRET`
  or cookie settings differ.
- Job heartbeats: SLA jobs, loops, inbox delivery, issue retention and cycle
  rollover each run once per period. Two runs per period means TS crons are
  still on.
- Outbox dead letters and delivery lag.
- Agent run failures and stuck runs.
- Desktop: feed responses (200/204 ratio), update installs, crash reports.

## Rollback

### Triggers

Roll back without further discussion when any of these lasts more than 5
minutes:

- Readiness not `READY` on all instances.
- 5xx rate above twice the TS baseline.
- Users signed out or failing to sign in.
- A data error: missing or wrong issues, comments or files for any user.
- Jobs not running, or running twice.

### Steps, from cheapest to last resort

1. **Traffic back to TS** **[AUTH]**. Flip the switch back. Turn TS crons on
   and Rust job runners off in one step. Data stays: TS reads what Rust wrote
   (rehearsed: main read the issue Rust created). The schema stays expanded;
   main's code works on it. Do not try to revert 0079 or 0080: rows written
   under the relaxed 0079 rule would make the old check fail.
2. **Back to the EVE transport** (after agent phase 2 only) **[AUTH]**. Set
   `FORGE_RUST_AGENT_TRANSPORT=eve`. If `forge_hosted` must go, `drop schema
   forge_hosted cascade` leaves every public table unchanged (rehearsed). Take
   the app backup first.
3. **Desktop** **[AUTH]**. Pause the bad release with a fallback promotion. Both
   feeds then offer the fallback, Electron through Squirrel and Tauri through
   its comparator (4e "Rollback" scenario).
4. **Restore from backup** — last resort, it loses writes since the backup
   **[AUTH]**. Restore the app unit (public, `drizzle`, `forge_hosted`) from
   the Neon branch or dump; restore the runtime unit separately only if it is
   the one damaged. Point TS at the restored database. The rehearsal restored
   both dumps and the app database matched the pre-cutover snapshot exactly.

## Known caveats

- Main orders issues by number only; Rust breaks ties by id. Lists with equal
  numbers across teams can show a different order. Same data.
- Main's `/api/desktop/releases/promoted` types artifact kinds as `dmg | zip`.
  After a rollback to TS, a promoted release with `tar.gz` rows lists them too.
  The Squirrel feed is not affected. Check the download page before a TS
  rollback that happens after phase 4.
- Under the native transport, Rust readiness also checks the `forge_hosted`
  schema, because only the native runtime uses the hosted delivery queue.
  Phase 5 step 1 must come before step 4, or readiness reports
  `SCHEMA_NOT_READY`. The EVE transport does not need `forge_hosted`.
- Under the native transport, a turn on a thread that was not imported fails
  closed, but not clearly. The user first sees "The agent runtime connection
  was interrupted", then "Forge could not complete this run." The runtime's
  "needs migration" reason is not shown. Nothing is written to the runtime
  journal, and the thread stays importable. This is why phase 5 requires the
  import to cover every EVE thread before the switch, not most of them.
- Live-provider checks were not run against real accounts in milestone 5.
  "Live-provider qualification on staging" lists exactly what each needs.
