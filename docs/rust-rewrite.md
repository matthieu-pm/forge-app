# Forge Rust rewrite

Target: retain the existing React UI code, design and interactions; replace the
backend, agents and jobs with Rust, and replace the Electron macOS host with
Tauri. This direction was explicitly selected on 2026-11-12. Frontend work adapts
the existing UI's server calls and desktop bridge rather than rewriting its
components in Rust. Existing product behavior and data remain authoritative.
The TypeScript server implementation stays runnable as the behavioral reference
until replacement paths are verified. No production cutover is part of local
implementation work. Older milestone notes mentioning a Rust frontend describe
the original scope, superseded by this React + Tauri direction.

Baseline source: `ac2f7eb` (the source selected in this chat's isolated worktree).
Working branch: `dev/forge-rust-rewrite`.

## Milestones and gates

Complete the implementation for a milestone, run the full regression gate, fix
failures, and only then begin the next milestone. Batch changes between gates;
do not run the suite after each small edit. Record skipped or unavailable checks
separately; a skipped check is not a pass. Do not weaken assertions to make the
gate pass.

| Milestone | Deliverable | Status |
| --- | --- | --- |
| 0 | Baseline inventory, reproducible Rust workspace, HTTP host, full test harness | Passed available gate; external-fixture checks pending |
| 1a | Credential compatibility, authorization, existing-schema persistence, command receipts and transactions | Passed available gate |
| 1b | Email/password lifecycle, sessions, workspace CRUD/switching and atomic invitation acceptance | Passed available gate |
| 1c | Independent recovery journal, signed archive compatibility and transaction publication | Passed available gate |
| 1d | ChatGPT OAuth, explicit account linking and desktop PKCE authorization | Passed available gate |
| 1e | Membership/invitation commands, workspace security policy and API-key management | Passed available gate; workflow delivery belongs to milestone 3 |
| 2a | Team lifecycle, membership, configuration, default catalogs and public team API | Passed available gate |
| 2b1 | Issue definitions, workflow rules and canonical classification | Passed available gate |
| 2b2 | Issue creation, editing, comments, relationships and history | Passed available gate |
| 2b3 | Server issue queries, filtering, facets and pagination | Passed available gate |
| 2b4 | Triage, recoverable issue lifecycle and cycles | Passed available gate; retention workers belong to milestone 3 |
| 2c1 | Shared projects, catalogs, milestones and posts | Passed available gate |
| 2c2 | Shared initiatives and planning queries | Passed available gate |
| 2c3 | Shared documents, revision history and legacy document recovery | Passed available gate |
| 2c4a | Saved views and shared team resources | Passed available gate |
| 2c4b | Product state and retained draft projections | Passed available gate |
| 2c4c | Account/workspace preferences and preference import | Passed available gate |
| 2c4d1 | Legacy source validation, content adapters and import manifests | Passed available gate |
| 2c4d2a | Authenticated import previews and private source checkpoints | Passed available gate |
| 2c4d2b | Canonical import execution, reconciliation and cleanup | Passed available gate |
| 3a1 | File contracts, grants and verified upload state machine | Passed available gate |
| 3a2a | Upload reservations, quotas and atomic file metadata publication | Passed available gate |
| 3a2b | Private blob adapters, delivery lookup and HTTP routes | Passed available gate; live provider qualification pending |
| 3b1 | Durable background jobs, fenced checkpoints, operator recovery and workflow retention | Passed available gate |
| 3b2 | Issue purge, source-bound copy cleanup and retention endpoint | Passed available gate |
| 3b3 | Shared SLA policies, reconciliation and durable breach jobs | Passed available gate |
| 3b4 | Account profiles, private avatar validation and concurrent profile edits | Passed available gate |
| 3b5a | Agent protocols, model routing, execution policy and scoped credentials | Passed available gate |
| 3b5b | Agent thread/run persistence, event ledger, approval and invocation reservations | Passed available gate |
| 3b5c | Live approval authority, exact input binding and single-use consumption | Passed available gate |
| 3b5d | Capability dispatch, current target authority and atomic approved team commands | Passed available gate |
| 3b5e | Agent attachments/artifacts, private bytes, integrity and retention | Passed available gate |
| 3b5f | Model credentials, provider discovery, connection management and routing catalogs | Passed available gate |
| 3b5g | Run-scoped model proxy, live credential authority and streaming HTTP delivery | Passed available gate |
| 3b5h | EVE runtime protocol, event normalization, durable cursors and cancellation | Passed available gate |
| 3b5i | Authenticated agent threads, local run preparation, ingestion and checkpoints | Passed available gate |
| 3b5j | Hosted run coordination, streaming, reconnects, limits and approval resume | Passed available gate |
| 3b5k | Agent HTTP endpoints, session/token boundaries and event streaming | Passed available gate |
| 3b5l | Capability HTTP, diagnostics and agent startup composition | Passed available gate |
| 3b5m | Native runtime authentication, capability callbacks and sandbox program orchestration | Passed available gate |
| 3b5n | Native Vercel sandbox creation, private files, bounded command streams and teardown | Passed available gate |
| 3b5o | Native authored-tool schemas, dispatch and approval binding | Passed available gate |
| 3b5p | Native model request formatting and provider conversation contracts | Passed available gate |
| 3b5q | Native model streaming transport and response interpretation | Passed available gate |
| 3b5r | Native authored-tool turn engine and checkpointed approval continuation | Passed available gate |
| 3b5s | Durable native run journal, ordered replay and worker fencing | Passed available gate |
| 3b5t | Supervised native workers, credential lifetime and approval replay receipts | Passed available gate |
| 3b5u | Native runtime HTTP admission, supervised hosting and durable approval delivery | Passed available gate |
| 3b5v | Durable conversation continuity, interrupted tool history and resolved attachments | Passed available gate |
| 3b5w | Application/native runtime transport, durable replay and coordinator integration | Passed available gate |
| 3b5x | Sandbox framework file/shell tools and isolated filesystem transport | Passed available gate |
| 3b5y | Persistent sandbox snapshots, session replacement and recovery fencing | Passed available gate |
| 3b5z | Engine workspace checkpoints, default file tools and conversation inheritance | Passed available gate |
| 3b5aa | Durable task lists and source-compatible context compaction planning | Passed available gate |
| 3b5ab | Automatic context compaction, private summaries and restart recovery | Passed available gate |
| 3b5ac | Bounded native tool displays and exact approval-input validation | Passed available gate |
| 3b5ad | Native public web retrieval, HTML conversion and durable read recovery | Passed |
| 3b5ae | Conversation token budgets and durable allowance continuation | Passed |
| 3b5af | Provider search request/response protocols and citations | Passed |
| 3b5ag | Provider search execution, durable receipts and cross-provider history | Passed |
| 3b6 | Scheduled agent-file retention and operational failure reporting | Passed |
| 3b7 | Product retention, published recovery receipts and expired desktop drafts | Passed |
| 3b8a | Invitation delivery policies, reminder mail and idempotent provider receipts | Passed |
| 3b8b | Durable invitation queue, live delivery authority and lifecycle recovery | Passed |
| 3b8c | Workflow health, native queue stalls and bounded operator diagnostics | Passed |
| 3b8d | Disposable local fixtures for original jobs, SLA and preference-import acceptance | Passed |
| 3b9a | Template authoring, team defaults and gated recurring definitions | Passed |
| 3b9b | Atomic template application into canonical issues and projects | Passed |
| 3b10a | Loop contracts, event filters, calendar scheduling and published model policy | Passed |
| 3b10b | Loop source contexts, definition commands, immutable runs, history and webhook receipts | Passed |
| 3b10c | Native loop event dispatch, schedule/cycle capture and expired-run reconciliation | Passed |
| 3b10d | Actor-scoped resource predicates and shared read projections | Passed |
| 3b10e | Live loop authority, model and run binding, durable artifact publication | Passed |
| 3b10f | Bound cloud loop execution, durable claims and decision settlement | Passed |
| 3b10g | Authenticated loop scheduler, bounded dispatch and native operator | Passed |
| 3b11a | Call transcript contracts, shared records, notes, actions and journaled retention | Passed |
| 3b11b | Meeting provider OAuth, deployment isolation and fenced credential publication | Passed |
| 3b11c | Native transcript synchronization, fenced recap publication and Calls operator | Passed |
| 3b12a | Billing contracts, configuration, country policy, calendar periods and usage authority | Passed |
| 3b12b | Exact FX, spending admission, currency capacity and cumulative invoices | Passed |
| 3b12c | Durable trials, atomic usage admission, settlement and original-period carryover | Passed |
| 3b12d | Verified subscription projection, paid proof, refunds and atomic event receipts | Passed |
| 3b12e | Billing management contexts, currency renewal intents and refund-renewal confirmations | Passed |
| 3b12f | Verified provider catalogue, invoice/refund proofs, native checkout and subscription reconciliation | Passed |
| 3b12g | Renewal mutations, signed webhook recovery, replacement proofs and authenticated billing summary | Passed |
| 3b13a1 | Ordinary question batches, typed answers and durable composer continuation | Passed |
| 3b13a2 | Mixed required-input deferral and original approval ownership across continuation | Passed |
| 3b13a3a | Private queued-input journal, handoff protocol and managed native adapter | Passed |
| 3b13a3b | App delivery ledger, background draining and authenticated recovery | Passed |
| 3b13a3 | Active delivery queue, authority handoff and recovery | Passed |
| 3b13b | Native child-agent execution, shared sandbox, usage and recovery | Passed |
| 3b14 | Post-baseline main features: outbox delivery, shared inbox, recurring generation, cycle close | Passed |
| 3b15 | Operations monitor, alert receipts, internal diagnostics and telemetry transport | Passed |
| 3b | Agent execution, approvals, streams, models, retention handlers, outbox, loops, calls and billing | Passed |
| 4a | Existing React server-call adapters and missing Rust feature contracts | Passed |
| 4b | Standalone React delivery against Rust, preserving routing, styling and interactions | Passed |
| 4c | Tauri macOS host behind the existing ForgeHost desktop interface | Passed |
| 4d | Tauri browser sign-in, session recovery and local Codex process bridge | Passed |
| 4e1 | Desktop release, update and operator routes | Passed |
| 4e | Packaged Tauri behavior, compatible release metadata and updater qualification | Passed for the integration gate; interactive packaged checks skipped (see 4e) |
| 5 | Migration rehearsal, full browser/database/desktop verification and cutover instructions | In progress. Done and gated (integration gate 3): rehearsal, readiness, browser walkthrough, cutover runbook, 5a and 5b. Left: runbook sign-offs D1 to D10, live-account checks, and the production steps, which each need the user's authorization |
| 5a | Local fixtures for Neon-guarded suites | Passed. The Neon phase is on by default in the gate since milestone 5 merged main, which fixed the 3 failures it found. Integration gate 3 ran it: 25 of 25 files, 568 tests |
| 5b | EVE conversation import | Passed (integration gate 3) |

The gate includes all original workspace test suites, TypeScript typechecking,
Rust workspace tests, Rust formatting and Clippy. Database, browser, live-provider
and packaged desktop acceptance require explicit isolated fixtures and must have
their own recorded results before the relevant milestone is complete.

## Implementation layout

- `rust/crates/forge-core`: shared domain rules and serializable contracts for
  Rust services and the retained React UI's HTTP adapters.
- `rust/crates/forge-server`: Rust HTTP host; runs on `127.0.0.1:3100` by default
  so the reference app can continue to run on port 3000.
- `rust/crates/forge-recovery`: R2 deletion-journal adapter using explicit SDK
  credentials, signed records and immutable object writes.
- Existing SQL migrations remain the schema authority during the port. Rust
  adapters must target the existing schema rather than invent an incompatible
  replacement data model.

## Commands

```sh
cargo run -p forge-server
bun run rewrite:verify
```

`FORGE_RUST_BIND` overrides the Rust listener address. With `DATABASE_URL`,
`BETTER_AUTH_URL` and `BETTER_AUTH_SECRET` configured, the host also serves the
ported email authentication/session and workspace routes. Verification mail uses
`RESEND_API_KEY` and `RESEND_FROM_EMAIL`; tests inject a local capture adapter.
`/api/health/ready` applies the reference readiness checks (milestone 5).

## Evidence

- Baseline TypeScript typecheck: passed for all three packages defining the task.
- Baseline and milestone 0: 2,959 reference tests passed; 661 skipped across 34
  files. Typechecking passed for all three packages defining the task.
- Rust milestone 0: 3 HTTP tests passed; formatting and Clippy passed. Liveness
  matches the reference JSON and cache/security headers.
- Inventory: 75 source areas, 125 routes and 75 SQL migrations with SHA-256
  hashes, recorded in `rust/reference-inventory.json`.
- Milestone 0 log: `.forge/rust-rewrite/milestone-0.log`.
- Existing PostgreSQL suites default to skipped without isolated test targets;
  these do not count as database acceptance for later milestones.
- Production, live providers, browser acceptance and packaged desktop: not run.

### Milestone 1a

- Full gate passed: all 2,959 enabled reference tests and TypeScript typechecking;
  Rust formatting, Clippy, and 18 Rust tests, including 8 real PostgreSQL tests.
- All 75 reference migrations applied successfully to a disposable local
  PostgreSQL cluster. The runner never reads the application's database URL.
- 144 authority cases, with 56 document contexts per case, are exported directly
  from the TypeScript implementation and compared with Rust. Canonical receipt
  hashes, password normalization and signed cookies also use reference fixtures.
- PostgreSQL checks cover concurrent idempotency, one committed effect/audit/
  outbox, rollback/retry, revoked authority, unavailable receipts, session fallback,
  and concurrent credential rate limiting.
- Log: `.forge/rust-rewrite/milestone-1a.log`.
- These are foundation adapters. They do not yet replace Forge's login or
  application routes. Loop-linked command authority deliberately fails closed
  until the loop implementation is ported. Recovery-enabled databases still
  require the independent deletion journal adapter before destructive operations.
- The 661 reference tests requiring external fixtures remain skipped. Local Rust
  PostgreSQL coverage is additional evidence, not a claim that those tests ran.

### Milestone 1b

- Full gate passed: 2,959 enabled reference tests, TypeScript typechecking, Rust
  formatting and Clippy, and 30 Rust tests. All 75 SQL migrations ran locally.
- New HTTP tests exercise signup, captured verification mail, verification JWTs,
  verified-email enforcement, login, sessions, workspace creation/listing, active
  workspace selection and logout. Further checks cover foreign-workspace access,
  forged cookies, CSRF origins, deferred refresh, duplicate-signup privacy,
  verification throttling, repeated links, concurrent session revocation, and
  concurrent workspace update/deletion.
- A real PostgreSQL acceptance test confirms that invitation acceptance at the
  Free plan member limit rolls back membership, invitation and session changes.
- Verification HTML is generated from the existing React email template, then
  filled and escaped by Rust at runtime. No JavaScript renderer is used by Rust.
- Feature ceilings and rollout parsing have 810 reference cases. Email
  verification JWT bytes match the installed Better Auth/Jose implementation.
- Log: `.forge/rust-rewrite/milestone-1b.log`.
- Live mail, OAuth, desktop login, recovery-enabled writes, other membership
  operations and the full web UI still await their respective milestones.

### Milestone 1c

- All enabled reference tests/typechecks and all 40 Rust tests passed, along
  with formatting and Clippy. The final Rust rerun also covers JavaScript number
  formatting when retrying an existing signed journal effect.
- The local runner now provisions two disposable PostgreSQL databases from all
  75 migrations: ordinary operation and recovery capture enabled. No application
  database credentials or remote test databases are used.
- Journal records and source hashes match exports from the reference signer.
  Records reject credential contents, unsupported fields and invalid patch shapes.
- Write transactions prepare independently before destructive SQL, publish after
  commit, and only acknowledge after publication. Confirmed rollbacks publish
  aborts. Unknown commit/publication outcomes retain a pending operation.
- Existing authentication, workspace and command adapters use the journal-aware
  database module. Databases with capture enabled reject unconfigured writes.
- R2 configuration/client construction is tested without network access. Live
  object requests and complete restore rehearsal remain part of release checks.
- Logs: `.forge/rust-rewrite/milestone-1c-recovery.log`,
  `.forge/rust-rewrite/milestone-1c-rust-tests.log`, and
  `.forge/rust-rewrite/milestone-1c-clippy.log`.

### Milestone 1d

- Full gate passed: 50 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, Rust formatting and Clippy.
- ChatGPT OIDC constrains discovery endpoints to the issuer and validates
  asymmetric signatures, audience, issuer, expiry, subject and transaction nonce.
  Ten signed identity cases are checked against Forge's existing verifier.
- Browser state is signed, database-backed, expiring and single use. Matching
  email addresses never implicitly merge accounts. Explicit linking requires the
  initiating live account/session and the provider email to agree.
- OpenAI access, refresh and ID tokens are transient; account rows store the
  verified provider identity association only.
- Desktop handoff uses the existing Electron-compatible one-time-code and PKCE
  protocol, including browser transfer cookies and the OAuth proxy. Tests cover
  replay, wrong verifiers, native origin headers and separation of native/browser
  PKCE transactions. Native UI and keychain adoption still belong to milestone 4.
- Provider tests use in-memory mock transport and ephemeral signing keys. No
  OpenAI login, provider credentials or external mail delivery were exercised.
- Log: `.forge/rust-rewrite/milestone-1d.log`.

### Milestone 1e

- Full gate passed: 64 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, Rust formatting and Clippy. The 661 external-fixture reference
  tests remain skipped. All 75 migrations ran against disposable local databases.
- Security defaults, 2,400 role/action decisions, eight entitlement cases, 20
  domain normalization cases and 2,168 subscription cases are compared with the
  reference. Trial expiry, refunds, cancellation and payment grace are evaluated
  at permission-check time, with live entitlement rows held during mutations.
- Version conflicts roll back domain changes. DNS challenges expire, remain
  bound to their workspace, and cannot verify a domain already claimed elsewhere.
  Domain verification tests inject TXT responses and never perform public lookups.
- Membership changes serialize owner checks and preserve an owner under competing
  demotions. Keys expose their raw credential only on creation, remain scoped to
  their creator/workspace, and honor the live creation policy and revocation.
- Invitation creation, resend, cancellation, recipient-only details, rejection,
  acceptance, invite-link reset and verified-domain joining use the existing
  schema. Mail delivery failures remain visible and can be resent. Invitation
  HTML is generated from the existing React templates for all supported roles.
- Recovery-enabled tests verify archived security defaults and updates; missing
  archive configuration rejects changes before mutating settings.
- New `/api/workspace/` JSON routes provide security, members, invitations, keys
  and joins for the Rust frontend. The existing invitation-details/rejection
  authentication paths are also available. The application UI is still pending.
- Workflow-backed invitation delivery/retries remain part of milestone 3. A
  workspace with that workflow enabled receives an explicit unavailable response;
  the Rust server never claims that an unowned workflow was queued.
- Logs: `.forge/rust-rewrite/milestone-1e-qualified.log`,
  `.forge/rust-rewrite/milestone-1e-rust-final.log`, and
  `.forge/rust-rewrite/milestone-1e-clippy.log`. The final Rust rerun includes the
  validation-response correction made after the full gate's Rust phase.

### Milestone 2a

- Full reference gate passed again: 2,959 enabled tests and all TypeScript
  typechecks. Final Rust verification passed 76 tests, formatting and Clippy;
  no Rust tests were skipped. The 661 external-fixture reference tests remain
  skipped and do not count as acceptance.
- Teams support creation, settings, directory/pagination, joining/leaving,
  administrative member additions, archiving and restoration within 30 days.
  Private visibility is applied before pagination. Directory memberships load
  in one batch rather than one database request per team.
- PostgreSQL admission/capacity and status-seeding triggers remain authoritative.
  Competing admissions leave no partial memberships or statuses. Competing team
  leads cannot both leave. Archive/restore preserves statuses and membership.
- The public team API supports bearer credentials, scopes, live authorization,
  rate limits, create receipts, updates and archives. Older idempotency records
  remain evidence after expiry and replay without inventing command history or
  repeating effects. Archived resources and revoked policy deny receipt replay.
- OpenAPI JSON and the existing Scalar documentation page are exported from the
  source contract as static Rust server assets, checked for drift by the gate.
  The documentation retains its existing external Scalar loader.
- 44 creation cases, 28 settings cases, ten slug cases and five key-name cases
  compare normalization against the source. This found and corrected Unicode
  length checks: the installed Zod version counts code points, while explicit
  JavaScript protocol length checks elsewhere still use UTF-16 units.
- Recovery-enabled tests reject an archive when preparation fails and confirm
  archived and restored team state is captured independently.
- Default definition data is exported from the reference; canonical statuses
  still come from the existing database trigger. Definition editing/workflows
  and issue classification belong to milestone 2b. Browser UI remains pending.
- Logs: `.forge/rust-rewrite/milestone-2a-qualified.log`,
  `.forge/rust-rewrite/milestone-2a-rust-final.log`, and
  `.forge/rust-rewrite/milestone-2a-clippy.log`. The final Rust rerun includes
  Unicode key-name and recovery lifecycle checks added after the full gate's
  Rust phase. All reference/data exports also passed their final drift checks.

### Milestone 2b1

- Full gate passed: 90 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. The 661 external-fixture reference tests
  remain skipped. Both disposable databases applied all 75 source migrations.
- Definition validation and normalization match 114 reference documents and
  18 transition cases. Branch expressions use an ECMAScript parser; UUID spelling,
  catalog limits, workflow references and label groups follow the source contract.
- Shared and team catalogs reload canonical statuses, assignments and visible
  issue counts. Private teams and their counts remain unavailable to nonmembers;
  issue-scoped keys do not also require the teams API scope.
- Definition saves serialize revisions and protect references in saved templates
  and recurring issues. Status/label replacement, assignment deduplication, audit
  and command receipts commit atomically. Competing template insertion and status
  deletion cannot leave a dangling reference.
- Classification rechecks live authority, expected status and transition rules.
  Archived labels can be retained but not newly assigned. Receipt replays never
  repeat effects, including malformed historical results and revoked permissions.
- Recovery tests reject changes before destructive SQL when independent
  preparation fails and confirm deleted status rows reach the archive adapter.
- Protected JSON routes now expose definition snapshots/saves and classification
  for the future Rust frontend. Issue CRUD, discussion and the UI remain pending.
- Log: `.forge/rust-rewrite/milestone-2b1-qualified.log`. The clean gate includes
  all corrections from the earlier diagnostic runs.

### Milestone 2b2

- Full gate passed: 107 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. All 75 source migrations applied to both
  disposable local databases. The 661 external-fixture reference tests remain
  skipped and are not counted as acceptance.
- 136 issue, planning-import and discussion contracts compare validation and
  normalization directly with the source. URL whitespace normalization follows
  the installed source validator; comment links use their separate stricter rule.
- Creation allocates canonical team numbers, imports legacy project/cycle
  references and creates sub-issues atomically. Tests cover competing commands,
  receipt replay, the active-issue capacity boundary and rollback without number
  gaps. Omitted assignment and explicit unassignment retain distinct behavior.
- Bulk edits use database revisions, reject stale batches without partial writes,
  preserve authoritative discussion behind redacted projections, and return fresh
  records on conflict or replay. Private teams and related projects remain scoped
  to the current actor's live access.
- Comments validate rich text, resolve eligible mention names on the server,
  preserve authorship through moderation and support versioned edits, deletion
  and restoration. Verified upload binding checks file ownership and metadata;
  byte upload, delivery and cleanup still belong to the file milestone.
- Subscriptions and reactions apply the user's desired state with no-op handling.
  Relationships support parents, children, reciprocal related links and blocking,
  with revision checks and database cycle guards. History uses attributed,
  body-free events and actor/view-bound pagination.
- New first-party HTTP endpoints expose these operations with workspace/session
  binding and CSRF protection. Creation attachment sources persist as private
  recovery jobs; their delivery worker and frontend remain pending.
- Recovery preparation failures leave no issue or history changes, and exact
  retries commit once. The existing deletion journal intentionally excludes
  ordinary issue title/status and history inserts; this is not a full event log.
- Log: `.forge/rust-rewrite/milestone-2b2-qualified.log`.

### Milestone 2b3

- Full gate passed: 115 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. The same 661 external-fixture reference
  tests remain skipped. Both local databases applied all 75 migrations.
- 208 query contract cases compare validation, defaults, Unicode limits and
  cursor-binding hashes with the source. JSON property order is normalized to
  the source schema before hashing, so equivalent requests can continue a page.
- A shared authorized SQL relation owns records, counts, facets, groups, project
  totals and milestone rollups. Private issue identities and project links are
  removed before these projections. Facets and groups have explicit bounds and
  a truncation flag.
- Queries support all source filter operators, literal text search, sort modes,
  nested issue expansion, personal views and triage/snoozed selection. Stable
  keyset cursors exclude later creations and bind to the actor and query, while
  every continuation rechecks live credentials and resource visibility. The
  creation cutoff does not freeze subsequent edits to existing issues.
- Real PostgreSQL tests cover pagination across a concurrent create, private
  membership revocation, every sort direction, stale/invalid cursors, authoritative
  status and label names, aggregate truncation and issue-only API credentials.
- `/api/workspace/issues/query` exposes the existing first-party contract with
  session/workspace binding. The source public REST contract exposes only teams;
  no new public issue endpoints were invented during this rewrite.
- Log: `.forge/rust-rewrite/milestone-2b3-qualified.log`.

### Milestone 2b4

- Full gate passed: 124 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. Both disposable databases applied all 75
  migrations. The 661 external-fixture reference tests remain skipped.
- Issues support revision-checked archive, unarchive, soft deletion and restoration.
  Exact receipt replay reports current availability after another actor's changes.
  Discussion, subscriptions and relationships survive recovery; inactive lists
  omit protected content and enforce the elapsed 720-hour recovery deadline.
- Tests cover competing lifecycle commands, restoration versus creation for the
  final capacity slot, bounded inactive pagination and live private-team access.
  Recovery-enabled writes require preparation and publish archive patches.
- Triage decisions clear triage/snooze state in the existing edit transaction,
  retain the issue identity, and publish one decision under competing commands.
  Shared triage settings require a live administrator session.
- Cycle schedules preserve existing dates, numbers, zones and issue memberships.
  Settings use the existing product-state encoding, revision checks and command
  receipt identity. Concurrent settings changes serialize; exact stale values
  remain safe no-ops. Recent history can include an older requested cycle number.
- 636 settings/timezone cases and 77 calendar cases match source behavior,
  including daylight-saving boundaries. Canonical timezone names are exported
  from the source Intl validator over the pinned Rust timezone vocabulary.
- First-party HTTP routes expose lifecycle, inactive issues, cycle snapshots and
  shared cycle/triage settings with the same session/workspace checks.
- Permanent purge, private-copy cleanup, byte deletion, recurrence and scheduled
  cycle closure/rollover remain with milestone 3's files and background workers.
  This milestone does not qualify a production retention service or frontend.
- Log: `.forge/rust-rewrite/milestone-2b4-gate.log`.

### Milestone 2c1

- Full gate passed: 134 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. The 661 external-fixture reference tests
  remain skipped. Optional-field mutation initially inserted null milestones into
  otherwise valid new projects; the defect was fixed before the successful gate.
- 64 contract/catalog cases, 10 date comparisons, 35 post reconciliation cases
  and five milestone identity cases match exports from the source implementation.
- Shared project saves preserve inaccessible team and dependency links, check
  current project scopes and membership, and reject stale revisions atomically.
  Exact retries reuse the existing `projects.save@1` receipt and recheck access.
- Project dependencies reject cycles. Milestone renames retain canonical IDs and
  prior aliases; description history and event attribution come from the server.
  Move, conversion and deletion update active, archived and recoverable issues in
  the same transaction, rejecting inaccessible or purging assignments.
- Post reconciliation preserves authorship and creation time, permits only the
  caller's reaction changes, and enforces author/admin editing rights. Existing
  private file rows bind to one post, supply verified metadata and detach when
  removed. Byte upload/download and cleanup workers remain in milestone 3.
- Catalogs preserve source product-state encoding and receipt identity, enforce
  live administrator sessions and revision checks, and prevent removing statuses
  or labels in use. Label usage counts include only visible projects.
- Authenticated HTTP routes expose projects and catalogs with workspace/session
  binding. The user interface and production qualification remain pending.
- Recovery acceptance checks preparation failure rollback and publication of
  removed project-team rows. All 75 migrations run in both disposable databases.
- Gate log: `.forge/rust-rewrite/milestone-2c1-qualified.log`.

### Milestone 2c2

- Full gate passed: 144 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. The 661 external-fixture reference tests
  remain skipped; both disposable databases applied all 75 source migrations.
- Initiative commands preserve source `initiatives.save@1` receipts, serialize
  numbering and version checks, and apply project membership as deltas. Access
  to linked projects is locked and rechecked on retries; disabled workspace or
  deployment settings reject writes. External credential transports remain denied.
- Shared initiative settings retain product-state encoding and receipt identity,
  use administrator sessions and compare-and-swap revisions, and serialize with
  content writes. HTTP qualification enables the flag only in the disposable
  test child process; production configuration is untouched.
- Initiative posts preserve attribution, moderation and caller-owned reactions.
  Completion timestamps survive unrelated edits and clear on reopening. Departed
  owners do not prevent unrelated changes; new owner selections require a current
  member. Attachments remain unavailable as in the reference initiative command.
- Snapshots project only visible children, teams and dependencies, and calculate
  issue/project progress from that same authorized set. Hidden project links are
  preserved on edits. Team projections are loaded in bulk for projects and
  initiatives, avoiding one database round trip per child project.
- Bounded planning lists/exports, resource details, rollups and relationship reads
  use resource-specific scopes and visibility before selection. Literal search
  escapes wildcard characters. Shared documents redact private origin backlinks;
  deleted documents and inactive issues stay outside ordinary query results.
- 66 initiative contract/settings fixtures match source behavior, including the
  Zod description default inside partial changes. The first gate found a missing
  HTTP route import; the second found this defaulting mismatch. Both were fixed
  before the final gate. Recovery checks cover removed initiative-project rows.
- Document mutations/sharing and the legacy unused direct-relationship wrappers
  are not claimed by these read APIs; canonical issue relationship writes already
  use the milestone 2b commands. The full UI remains pending.
- Gate log: `.forge/rust-rewrite/milestone-2c2-final.log`.

### Milestone 2c3

- Full gate passed: 158 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. The 661 external-fixture reference tests
  remain skipped. Both disposable databases applied all 75 source migrations.

- Document content, source and command normalization match 142 source fixtures,
  eight size/depth/node boundaries, 11 environment flag cases, 20 reviewed-import
  comparisons and 10 lossless draft-retention cases.
- Canonical `documents.write@1` commands serialize source visibility, revision
  checks, history, receipts and outbox events. Replays recheck current authority;
  conflicting edits return a freshly authorized snapshot without durable effects.
- Shared reads preserve current team/project/issue visibility, owner/admin delete
  rights and administrator-only workspace sharing. Sharing exposes the document
  without disclosing private source metadata. Deleted content stays out of reads
  and history; uncertain create/delete receipts can acknowledge existing tombstones.
- History pages retain 30 descending revisions. Restoring content appends history,
  refuses stale revisions and rejects unsafe snapshots. Unsafe stored bodies stay
  recoverable as raw data with an explicit marker. Team sections validate new
  placements, preserve unchanged legacy placements and restore removed sections at
  the root without overwriting current board state.
- Explicit legacy imports consume only the author's exact reviewed team copy or
  the selected project copy. Divergent duplicate or removed sources conflict;
  unrelated resources and other authors' writing remain intact. Canonical IDs,
  including tombstones, move remaining personal copies into raw recovery drafts
  through a helper to be integrated with product-state writes in milestone 2c4.
- Bounded JSON parsing supports the source's 64-node depth through HTTP, PostgreSQL,
  planning details and history. The document routes accept valid Unicode bodies
  larger than the ordinary 2 MiB HTTP limit while enforcing the source content
  limit. Request bytes and JSON container nesting are bounded separately.
- Database acceptance covers concurrent edits, rollback on history failure,
  sharing/revocation, deletion, imports and feature gates. HTTP checks include
  session/workspace binding, nested content and large Unicode bodies. Recovery
  checks verify tombstone rollback on preparation failure and journal publication.
- The document editor, upload/download transports and production qualification
  remain with later milestones. No production state was modified.
- Gate log: `.forge/rust-rewrite/milestone-2c3-final.log`.

### Milestone 2c4a

- Full gate passed: 170 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. The 661 external-fixture reference tests
  remain skipped. Both disposable databases applied all 75 source migrations.

- Shared resource boards keep sections, normalized browser links and ordering in
  one revisioned row. `team-resources.write@1` saves serialize with document
  section changes, return current state on conflicts and reauthorize exact retries.
  Invalid links, missing sections, private sources and external transports are
  rejected before a business effect.
- Versioned saved-view definitions preserve every filter and display option.
  Personal, workspace and team visibility always respects a team restriction;
  favorites remain personal. Owners and shared-view administrators can edit with
  revision checks. An admin can make another creator's view personal and receives
  only the acknowledgement before losing access, including access to later retries.
- Saved views recheck referenced teams, projects, issues and members. Unavailable
  or unsupported references remove the definition from the usable directory and
  return an error; execution never silently drops a filter. Initiative filters
  stay unavailable, matching the current source even when initiatives are enabled.
- Project-view execution filters only authorized canonical projects, redacts hidden
  team/dependency links and returns all readable identities separately from filtered
  results. Closed-item modes and stable ordering match 30 source query examples.
  Both project catalogs and saved-view directories enforce the source's 500 limit.
- 131 definition/mutation/resource cases and 14 URL normalization examples are
  exported from the source. HTTP routes use the current workspace/session binding.
  The feature flag is enabled only in the disposable test process.
- Deletion clears view favorites without deleting underlying work; recovery
  acceptance checks atomic rollback and tombstone publication. Lock-wait acceptance
  checks that a project reference is rejected if membership is revoked while the
  save waits for the project row. Shared board and view edits include concurrent
  revision/last-slot admission checks.
- Document and saved-view acknowledgements preserve caller-supplied UUID spelling,
  matching source receipts; SQL lookup still uses typed UUID identities. Revision
  increments reject integer overflow before any mutation.
- Product-state persistence, explicit legacy imports, the Rust UI and production
  qualification remain pending.
- Gate log: `.forge/rust-rewrite/milestone-2c4a-final.log`.

### Milestone 2c4b

- Generic product state stays bound to the current workspace and session. Reads
  return only the owner's personal state and authorized shared configuration;
  writes recheck current team access, administrator rights and feature ceilings.
  Canonical project/initiative commands, catalogs and cycle settings dispatch to
  their existing transaction handlers instead of creating competing copies.
- Opaque values retain their original string bytes in the existing double-encoded
  storage format. Exact retries use command receipts; stale writes that already
  equal the stored value acknowledge the existing revision. Creation-file
  tombstones cannot be republished by refreshing their revision.
- Recovery projections inspect only protocol-declared issue/project identities.
  An unavailable project hides the entire dependent command batch. Inactive issue
  copies stay private and recoverable until the existing deletion deadline;
  immutable batches require restoration or explicit discard before replacement.
  Expired issue edits become an inert review proposal, never an automatic replay.
- Inbox saves merge recoverable hidden writing, while canonical document copies
  move into retained drafts even when the requested local value is null. Neither
  projection drops unrelated draft text nor exposes private underlying resources.
- The source oracle covers 11 command contracts, 14 storage-key classifications,
  600 copy projections/identity extractions and 122 retention examples. Database
  acceptance covers ownership, access revocation, retry/conflict behavior,
  recoverable and expired issues, canonical dispatch and document/file copies.
  HTTP acceptance includes session binding and Unicode values exceeding 2 MiB.
- The first gate caught a Clippy warning and a fixture that attempted to renew a
  deletion deadline. The fixture now uses a separately created expired issue; the
  database recovery guard and behavioral assertions remain intact.
- Full gate passed: 178 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. The 661 external-fixture reference tests
  remain skipped. Both disposable databases applied all 75 source migrations.
- Gate log: `.forge/rust-rewrite/milestone-2c4b-final.log`.

### Milestone 2c4c

- Account choices and workspace view settings use independent per-field versions.
  Concurrent changes to unrelated fields merge; a conflicting patch rolls back in
  full and returns a fresh owner-only snapshot. Exact command retries return the
  latest snapshot without repeating a mutation. Session and originating workspace
  checks apply before durable receipt lookup.
- Preference schemas and defaults are compiled into a checked-in data description;
  Rust performs all runtime validation, normalization and decoding. The exporter
  fails on unknown validation rules, and the gate detects descriptor drift. The
  application requires no JavaScript preference runtime. Unknown stored fields are
  retained, invalid supported fields decode independently, and future storage
  versions reject writes.
- Reviewed imports require explicit ownership confirmation and a keep/import
  choice for every supported field. Each field compares both its version and its
  reviewed baseline value/presence before applying. Conflicts remain reviewable;
  no batch is silently retried with refreshed expectations.
- Original source text and baseline values live in the existing private content
  table. Checkpoints and receipts contain identity/progress only. Saved sources
  must still match the owner's exact stored copy, including on receipt replays;
  recovery wrappers verify their enclosed key and original raw text.
- Imports accept only the source's supported general, call and notification
  settings. Foreign accounts, future source versions, corrupt envelopes and
  unsupported fields remain excluded with an explanation and retained raw source.
- HTTP routes retain synchronization/import/agent-guidance feature gates. An
  unavailable guidance patch produces no partial preference change. Person names
  require both flags and current team-read authority; the directory returns only
  current workspace members' IDs, names and usernames, never their email addresses.
- Source comparison covers 3,619 field cases, 3,627 command cases, 31 decoding
  examples, 74 source inspections/fingerprints, 74 reviewed plans and six resource
  prefixes. Database checks include owner isolation, both concurrency outcomes,
  audit-failure rollback, stale/changed sources, unversioned targets, unsupported
  field versions, malformed durable receipts and private-content separation. HTTP checks cover gates and
  session binding, including JSON's equivalent integer/decimal literal spellings.
- The first gate exposed two fixtures inserting an already-provisioned preference
  row; they now update that row. Assertions and production constraints remain
  unchanged. During review, unsupported field-version values were also made to
  conflict rather than being treated as an unset field.
- Receipt validation also rejects malformed import IDs. Its fixture seeds imported
  evidence with a matching audit row, preserving the source database's prohibition
  on rewriting a completed receipt. An unavailable result never repeats the effect.
- Full gate passed: 191 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. The 661 external-fixture reference tests
  remain skipped. Both disposable databases applied all 75 source migrations.
- Gate log: `.forge/rust-rewrite/milestone-2c4c-final.log`.

### Milestone 2c4d1

- Import requests retain the reference's identity, revision, review choice, file
  index and cutover boundaries. Source inventories deduplicate exact key/byte
  pairs, sort with the existing ICU ordering, preserve raw text and compute stable
  source, record and manifest fingerprints. Limits count all source bytes and
  records, including quarantined records.
- Team, triage and cycle issues normalize through the existing issue contracts.
  Project and optional content adapters preserve stable source paths and identify
  canonical projections for mandatory live review. Child-title drafts and
  unsupported historical content remain in private sources; inventory creation
  does not publish work or replay notifications.
- Versioned adapters independently validate initiatives, milestones, documents,
  saved views, sections and links. Ambiguous sharing/ownership is quarantined.
  Project links and unsupported initiative-scoped content remain excluded instead
  of being widened to another scope. Disabled modules retain their source data.
- Legacy files require nonempty canonical Base64, valid names/media types and
  matching recorded checksums/sizes. SHA-256 bytes and UTF-16 legacy attachment
  anchors match the reference. Existing canonical file IDs cannot stand in for
  missing legacy source bytes.
- Source fixtures cover 40 request variants, 15 file cases and 43 manifests across
  core-only, enabled-content and disabled-content modes. Comparisons include every
  source/record identity, state, normalized payload, checksum and fingerprint.
  Rust uses concise validation messages instead of Zod's serialized exception
  arrays; validation-message text and JSON-parser wording are not byte-compared.
- No new import execution routes are exposed by this foundation milestone.
  Authenticated preview, live-target checks, reviewed execution, file finalization
  and reconciliation/cleanup remain with milestone 2c4d2.
- Full gate passed: 192 Rust tests, all 2,959 enabled reference tests, TypeScript
  typechecking, formatting and Clippy. The 661 external-fixture reference tests
  remain skipped. Both disposable databases applied all 75 source migrations.
- Gate log: `.forge/rust-rewrite/milestone-2c4d1-final.log`.

### Milestone 2c4d2a

- Added authenticated, owner-scoped import preparation and listing under
  `/api/workspace/imports/prepare` and `/api/workspace/imports`. Source payloads
  are loaded from private product state using the active workspace and session.
- Checkpoints retain source checksums and entry identities separately from exact
  source bytes. Every reload rebuilds content from the preserved backups;
  missing or modified backups quarantine unresolved entries and report inventory
  discrepancies. Concurrent previews reuse one checkpoint for the same sources.
- Preserved completed-source suppression, module-change re-inventory, retained
  backups and completed-manifest reference context. Client previews omit that
  context, source bodies and historical authorship payloads, and bound visible
  records and attachment bytes. Conflict candidates refresh through current
  resource visibility instead of retained server content.
- Reference fixtures evaluate the source's checkpoint encoding, preview,
  dependency and reference-selection functions directly. Database acceptance
  exercises source preservation, ownership, concurrent previews, stale sessions,
  damaged backups, changed live drafts, permission revocation and feature gates.
- Import effects, reviewed choices, file finalization, reconciliation and cleanup
  remain in 2c4d2b. No imported canonical record is created by preparation.
- Full milestone gate passed: **199 Rust tests**, **2,959 enabled TypeScript
  tests**, all typechecks, source-reference drift checks, formatting and Clippy.
  The original **661 skipped tests in 34 files** remain skipped; they are not
  counted as executed acceptance.
- Gate log: `.forge/rust-rewrite/milestone-2c4d2a-final.log`.

### Milestone 2c4d2b

- Added command-backed batches with live authorization on receipt replay, ten-record
  limits, graph and workspace locks, per-record SQL savepoints and atomic import
  checkpoints, audit events and outbox publication. Failed records remain private
  and retryable while successful records retain their canonical identities.
- Dependency resolution prefers the reviewed source snapshot and checks completed
  reference mappings against the original owner, preserved bytes and current
  resource visibility. Aliases, canonical projections and changed shared records
  require current comparisons; an imported revision marker cannot authorize a
  duplicate canonical record.
- Added explicit reviewed choices and destination confirmation. Canonical project
  and initiative commands, issue field resolution, resource boards, document
  revisions and view reference validation are shared with ordinary writes.
- File finalization checks source checksums, verified upload intents, ownership
  and attachment targets. Legacy inline conversion preserves anchors and widths;
  attaching a file does not silently accept unrelated later shared edits.
- Reconciliation checks the locked backups, record fingerprints, relationships and
  attached files. Completion and cleanup require the current report fingerprint
  and acknowledgement of retained exclusions. Cleanup compares exact source
  bytes, preserves newer drafts and existing favorites, and retains private
  recovery backups. Explicit retry can reopen an uncleaned settlement.
- Added authenticated read, batch, choice, file, retry, pause, report and cutover
  endpoints beneath `/api/workspace/imports`. These are first-party services;
  the import UI and provider-backed upload transport remain later milestones.
- Full milestone gate passed: **208 Rust tests**, **2,959 enabled TypeScript
  tests**, all typechecks, source-reference drift checks, formatting and Clippy.
  The reference suite still skips **661 tests in 34 files**; hosted/provider
  acceptance remains separately qualified.
- Gate log: `.forge/rust-rewrite/milestone-2c4d2b-final.log`.

### Milestone 3a1

- All 215 Rust tests and 2,959 enabled reference tests passed; the 661
  fixture-dependent reference tests remain skipped. Typechecking, source exports,
  formatting and Clippy passed. The final suite exposed a test mutex-scope lint;
  its lexical-scope fix passed a separate full-workspace Clippy check.
- Added 220 schema cases, 10 storage-reference cases, 162 signed grant cases and
  144 streamed verification cases exported from the owning TypeScript code.
  Byte-stream cases run that source in Node, matching the server/test runtime;
  Bun 1.3.5 mishandles a UTF-8 BOM split across one-byte chunks.
- Upload orchestration verifies bounded streamed size, SHA-256, UTF-8 and JSON,
  cancels readers, preserves retryable outages and rejects permanent failures.
  JSON syntax inspection is iterative and accepts JavaScript's large numeric
  literals and escaped surrogates without allocating a recursive value tree.
- File grants bind actor, workspace, target, purpose and expiry. Reads recheck
  current authority and metadata after blob I/O; revocation, replacement and
  grant expiry during the read prevent delivery. Storage/format adapters remain
  part of 3a2; these contracts do not expose production file routes yet.
- Logs: `.forge/rust-rewrite/milestone-3a1-final.log` (all suites/typechecks;
  initial mutex lint) and `.forge/rust-rewrite/milestone-3a1-clippy.log` (fixed).

### Milestone 3a2a

- Full gate passed: 224 Rust tests, 2,959 enabled reference tests, TypeScript
  typechecking, formatting, Clippy and all source export checks. The 661
  fixture-dependent reference tests remain skipped.
- PostgreSQL reservations preserve exact-input idempotency, account capacity
  across workspaces, workspace-wide admission, rolling completed bytes, fixed
  expiry and five token attempts per hour. Publication rechecks live resource
  authority, subscription access and verified MIME against workspace policy.
- Publication writes one file, reservation result, receipt, audit and outbox event
  atomically. Direct issue/project uploads remain unbound until an authorized
  content command attaches them. Agent attachments use the existing type allowlist
  and 24-hour expiry; documents preserve their canonical owner.
- Nine new database tests cover concurrent admission/publication, scope and
  private-team revocation, paid-plan downgrade, unsupported verified content,
  ownership, missing receipts, revoked-user cancellation and delayed cleanup.
  Cleanup preserves orphan inventory, waits out issued tokens and revisits deleted
  bytes after an hour to catch delayed provider writes.
- The first gate found two fixtures using the public plan name `starter` where
  the current SQL schema stores `basic`; corrected fixtures passed the full gate.
- Log: `.forge/rust-rewrite/milestone-3a2a-final.log`. Production storage, HTTP
  transport, provider acceptance and file previews remain in 3a2b.

### Milestone 3a2b

- Full gate passed: 232 Rust tests, 2,959 enabled reference tests, TypeScript
  typechecking, formatting, Clippy and source export checks. The 661
  fixture-dependent reference tests remain skipped.
- Added bounded local/private blob adapters, exclusive local writes, cancellation
  cleanup, source-compatible provider tokens and upload/delivery HTTP routes.
  Provider request shape, failures, redirects and timeouts are exercised against
  a local HTTP fixture; live provider acceptance remains unqualified.
- Delivery rechecks current resource and attachment ownership, thread visibility,
  historical loop scope and source activity. Reads verify size and checksum before
  returning bytes and recheck authority after storage I/O.
- Preview responses retain the existing sandbox, headers, HTML/SVG allowlists and
  byte limits. Reference exports cover 72 storage configurations, three signed
  provider tokens, 52 detector inputs and 64 complete rendered responses.
- The gate caught an HTML MIME-classification difference in the binary detector;
  excluding its text guesses restored the owning source's UTF-8 classification.
  Native browser preview qualification remains part of milestone 5. The unused
  internal resource-file service will be considered with agent tool integration.
- Log: `.forge/rust-rewrite/milestone-3a2b-final.log`.

### Milestone 3b1

- Full gate passed: 246 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and source export checks. The 661 fixture-dependent
  reference tests remain skipped. Log: `.forge/rust-rewrite/milestone-3b1-rerun.log`.
- Durable jobs preserve immutable enqueue identities, exclusive leases,
  generations, bounded retry/backoff and deferral without consuming an attempt.
  SQL effects and checkpoints share one transaction and recheck ownership before
  commit. All mutations prepare the independent deletion journal when enabled.
- External steps persist intent before invoking providers. Retries retain the
  original idempotency key and deadline; ambiguous effects require evidence and
  explicit quiescence, followed by a separate replay action. Recovery is itself
  idempotent and records the database identity without exposing private payloads.
- Tests kill real worker processes before and after commit, delay execution past
  lease expiry with real database locks, race enqueue/claim/recovery, and verify
  provider deadlines, cancellation, redacted inspection and retained checkpoints.
  Ninety-three input/hash/operator cases are exported from the owning source.
- Workflow retention freezes each daily cutoff and drains terminal records in
  500-row checkpoints, preserving active/recent records. Recovery-enabled deletion
  is covered. The new `forge-jobs` binary requires an explicit database/environment
  and provides list, inspect, reap, schedule-retention, run, resolve and replay.
  SLA dispatch and host-wide telemetry transport remain in later job integration.
- The first gate found an async SQL-executor lifetime issue in batched timeout
  setup; ordinary SQL statements resolved it. Compile-time test fixes and the
  complete rerun passed before moving to issue retention.

### Milestone 3b2

- Full gate passed: 253 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and export checks. The 661 fixture-dependent reference tests
  remain skipped. Log: `.forge/rust-rewrite/milestone-3b2-rerun.log`.
- Issue purge claims preserve the fixed 720-hour recovery deadline and prevent
  later writes from refilling cleared content. Bounded groups drain files, upload
  intents, loop snapshots/events/approvals/artifacts, private local copies and
  history before scrubbing the source. Independently shared documents survive.
- Failed byte deletion retains metadata and a sanitized retry marker. Live loop
  artifact reservations wait out their 20-minute lifetime; late agent writes are
  still constrained by the authoritative database fences. Copy cursors and final
  relationship cleanup share workspace/graph locks and SQL transactions.
- Added the secret-gated `/api/internal/issue-retention` endpoint and operational
  heartbeat updates. Failed cleanup never advances successful-job freshness.
  Tests use a third disposable database so global purges cannot interfere with
  ordinary lifecycle fixtures; all three databases use the same 75 migrations.
- The first gate exposed two fixture assumptions: direct expiry increments the
  issue revision, and the existing journal captures deletion/storage identifiers
  rather than purge markers or removed private content. Tests now use the current
  revision and assert the source-owned journal contract plus the actual scrubbed
  database state. The journal's field coverage remains unchanged.

### Milestone 3b3

- Full gate passed: 263 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and source export checks. The 661 fixture-dependent reference
  tests remain skipped. Log: `.forge/rust-rewrite/milestone-3b3-rerun.log`.
- SLA policies retain tenant-owned team/status validation, current admin authority,
  optimistic revisions, command replay and atomic outbox publication. The existing
  PostgreSQL calendar/lifecycle engine remains authoritative; no migrations changed.
  Exported 332 schema cases and 12 gate/reconciliation hash fixtures.
- Durable breach jobs preserve the issue's committed intent and frozen deadline.
  Gate observations commit before deferral, while the breach effect/checkpoint
  remains atomic. Deferral consumes no retry attempt; unknown availability requires
  an explicitly versioned reconciliation with evidence. Issue views, history,
  policy and jobs use the same gate provider.
- PostgreSQL acceptance covers canonical member issue creation, system history,
  calendar/DST boundaries, policy races and replay, revoked admin permissions,
  tenant-owned references, duplicate workers, future deferral, interrupted gates,
  stale evidence and reconciliation replay. HTTP acceptance covers bound session
  context, live authorization, scheduler secrets and redacted failure responses.
- Added `/api/workspace/sla`, `/save`, `/reconcile`, the internal SLA scheduler
  endpoint and `forge-jobs run-sla`. HTTP scheduling requires
  `FORGE_SLA_JOBS_ENABLED=true` and `CRON_SECRET`; SLA rollout/deployment settings
  still control worker behavior. No hosted scheduler has been activated or tested.
- The initial gate caught a complex row-type lint and a private-field access in
  the HTTP fixture. A named database row and the existing configured-database
  constructor fixed both; the complete rerun passed before the next milestone.

### Milestone 3b4

- Full gate passed: 271 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and export checks. The 661 fixture-dependent reference tests
  remain skipped. Log: `.forge/rust-rewrite/milestone-3b4-rerun.log`.
- Profiles preserve session/workspace binding, normalized fields, protected-field
  rejection, username uniqueness and whole-profile optimistic concurrency using
  the existing account timestamp. Revisions advance even within one millisecond.
  Receipts contain only identity/revision; profile edits emit no content outbox.
- Avatar validation enforces canonical base64, the existing 2 MB decoded limit
  and actual PNG/JPEG/WebP signatures. Source fixtures include 102 input cases
  and 14 cases evaluated by the owning avatar validator. Full-size avatars and
  explicit removal are exercised through `/api/account/profile`.
- PostgreSQL tests cover competing edits, stale writes, private receipt contents,
  revoked-session replay, other-account isolation, username collisions and full
  rollback after an injected audit failure. Read/write behavior remains behind
  `FORGE_PROFILE_EDITING_ENABLED`; disabled reads still require authentication.
- The initial gate found one nested-if lint. It was corrected, and the complete
  rerun passed with no behavioral test failures.

### Milestone 3b5a

- Full gate passed: 277 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and source export checks. The 661 fixture-dependent reference
  tests remain skipped. Log: `.forge/rust-rewrite/milestone-3b5a-rerun.log`.
- Agent contracts cover commands, runtime events, capabilities, local ingestion,
  model selections, attachments and artifact inputs. Payload checks preserve the
  owning source's byte limits and recursive credential redaction checks.
- Model routing retains automatic complexity signals, manual selection, effort
  fallback and runtime selection. Feature controls, budgets, provider funding and
  qualification evidence preserve source decisions and error ordering.
- Capability, local-event, model-access and artifact tokens are byte-compatible
  with the owning JOSE implementation. Fixtures cover claim types, expiry, header
  handling, signatures and run/user/resource binding. Live database authority is
  still required by the adapters that consume these credentials.
- Reference exports include 1,854 contract cases, 17 payload safety cases, 200
  feature cases, 64 controls, 16 budget decisions, 40 provider decisions, 38
  qualification assessments, 81 routes, 40 minted tokens, 314 token verifications,
  11 binding cases and nine capability-scope mappings.
- The initial gate found one character-classification lint; the complete rerun
  passed after correction. Agent execution, provider integration and the UI remain
  pending; this milestone does not expose an executable agent endpoint.

### Milestone 3b5b

- Full gate passed: 285 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and export checks. The 661 fixture-dependent reference tests
  remain skipped. Log: `.forge/rust-rewrite/milestone-3b5b-final.log`.
- Thread and run storage preserves workspace/creator filters, exclusion of loop
  threads from ordinary chat lists, last-run state, nullable patches and runtime
  identity constraints. Usage windows are inclusive/exclusive for costs; active
  runs are counted independently of the billing window.
- The event ledger preserves source-event replay, per-run sequence numbers and
  the original five-attempt append policy. Payload safety is checked before
  replay. Thread cursors remain per-run, with occurrence/sequence ordering.
- Approval storage preserves nonce uniqueness and atomic state comparison.
  Capability reservations preserve the original input hash and completed result
  for the service to validate before replay. Model preferences retain the current
  schema constraints. These are trusted persistence adapters, not exposed routes;
  current-actor and target authorization belong to the next service integration.
- Eight PostgreSQL/recovery cases cover competing appends/reservations/decisions,
  identity filters, explicit nulls, billing boundaries, nested JSON, rollback of
  approval/event pairs, failed journal preparation and archived reservation
  deletion. The journal retains its existing identifier/deletion field coverage.
- Initial gates found a SQLx generated-conversion incompatibility and two test
  lints. Explicit bounded JSON row decoding fixed the conversion without changing
  dependencies; the final complete gate passed after all corrections.

### Milestone 3b5c

- Full gate passed on the first run: 291 Rust tests, 2,959 enabled reference tests,
  typechecking, formatting, Clippy and source export checks. The 661
  fixture-dependent reference tests remain skipped.
  Log: `.forge/rust-rewrite/milestone-3b5c.log`.
- Approval fingerprints preserve the source's ICU locale ordering and JavaScript
  numeric-key/number serialization; command-receipt hashing remains distinct.
  Source exports cover fingerprints, program manifests and eight complete approval
  lifecycles evaluated by the existing service and its in-memory adapters.
- Live sessions, API-key scopes, memberships and active agent runs are rechecked.
  Requests bind user/workspace/run identity; exact capability/version/input hashes
  control single-use consumption. Program grants retain manifest-scoped reuse,
  original expiration ordering and exact-approval preference over fallback grants.
- Request/resolution events and run-state changes now share the approval SQL
  transaction. A denied action resumes the turn with a denied tool result.
  Canonical command adapters can consume an approval inside their own prepared
  transaction so failed effects cannot spend the approval.
- PostgreSQL coverage compares every exported lifecycle step and races requests,
  resolutions and consumption. Revoked sessions/memberships, wrong runs/scopes,
  expired grants, unsafe summaries, event-write failures and journal preparation
  failures leave unauthorized or incomplete changes uncommitted.
- Agent authority now uses the same bounded JSON decoder as run storage, allowing
  deeply nested stored selections while still denying unported loop authority.
  Runtime dispatch and agent HTTP routes remain pending.

### Milestone 3b5d

- Full gate passed on the first run: 298 Rust tests, 2,959 enabled reference tests,
  typechecking, formatting, Clippy and source export checks. The 661
  fixture-dependent reference tests remain skipped.
  Log: `.forge/rust-rewrite/milestone-3b5d.log`.
- The production registry's five capability descriptors are exported from the
  owning source into a separate runtime artifact, checked by the full gate.
  Three hundred input cases verify normalization, defaults and strict shapes.
  The gateway preserves authority/policy/version/input ordering, private team
  visibility, run binding and output/inline byte limits.
- Approved team updates consume the exact approval inside the existing command
  transaction with the SQL effect, receipt, audit and outbox. Replays reauthorize
  the saved target. Legacy invocation evidence requires a matching source hash
  and successful result; ambiguous records require reconciliation.
- Added an optional command fence hook before agent authority locks. Team
  capability commands and approval requests use the same workspace/run lock
  order, covered by concurrent execution. Ordinary command handlers retain their
  previous default. Team settings writes reuse the existing mutation code.
- Acceptance covers duplicate delivery, permission revocation, expired run
  authority, private reads, invalid requests, failed SQL effects, legacy receipts,
  concurrent approvals and failed journal preparation without spending approval.
- Artifact capability dispatch has an injected owning-service boundary and
  validates its public projection. The actual artifact/attachment byte lifecycle
  is the next milestone; no agent execution HTTP endpoint is exposed yet.

### Milestone 3b5e

- Full gate passed: 307 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and source export checks. The 661 fixture-dependent
  reference tests remain skipped. Log: `.forge/rust-rewrite/milestone-3b5e-final.log`.
- Agent attachments preserve ordered, private resolution, canonical base64,
  upload policy, per-file/per-turn limits and expiration. Artifacts preserve
  deduplication, permissive content decoding, empty files and legacy download
  tokens. Both verify byte length/checksum and recheck access after storage I/O.
- Artifact metadata and its event publish atomically. Failed publication probes
  acquire the publication lock before deciding whether metadata owns the bytes;
  failed recovery publication cannot delete a committed object's content.
- Retention prepares the independent journal before deleting bytes, rechecks rows
  under locks, retries provider failures and serializes competing workers. Expired
  loop upload reservations preserve published objects and remove only abandoned
  bytes. Loop-authorized reservation/publication still belongs to the loop work.
- Source exports cover 96 configuration cases and 90 content-decoding cases.
  PostgreSQL acceptance covers cross-user access, revocation during I/O,
  corruption, atomic rollback, retention races and journal failure modes. The
  local storage adapter also verifies empty agent objects and exclusive writes.
- The initial gate found one test lock-scope lint; all functional tests passed.
  After correction, the complete gate passed. Runtime/HTTP composition and live
  provider qualification remain pending.

### Milestone 3b5f

- Full gate passed: 320 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and export checks. The 661 fixture-dependent reference tests
  remain skipped. Log: `.forge/rust-rewrite/milestone-3b5f-rerun.log`.
- Existing AES-256-GCM credential envelopes retain workspace/connection binding;
  Rust can decrypt the source's envelopes and produces identical ciphertext with
  fixed test nonces. Runtime encryption uses fresh operating-system randomness.
  Provider errors, public summaries and recovery records omit credentials.
- Provider discovery preserves official endpoints, authentication headers, manual
  fallback, model filtering, locale ordering, capability heuristics and limits.
  Custom endpoints validate all DNS answers, pin public addresses, disable
  redirects/proxies and bound response size/time. IPv6 classification additionally
  normalizes expanded spellings so loopback cannot bypass address checks.
- Connections and catalogs publish atomically after fresh authorization. Refresh
  failure preserves the earlier catalog and records repair status; overlapping
  refreshes cannot overwrite newer results. Read, write and routing scopes remain
  distinct, with current membership, role and API-key checks.
- Managed models retain deterministic workspace identities, environment-backed
  credentials and configured/default catalogs. Catalogs exclude inaccessible,
  unavailable and expired entries. Runtime credential delivery remains separate.
- Removing a selected connection now clears affected thread preferences before
  deleting the connection, avoiding the existing manual-selection FK/check
  conflict. Both deletions are journaled in order. Publication takes the workspace
  fence before run locks, including concurrent agent refresh/deletion coverage.
- Source fixtures cover 12 credential envelopes, 120 catalog cases, 37 addresses,
  10 URL cases and 24 managed configurations. The initial gate passed; additional
  deletion/concurrency cases exposed a test-fixture setup error, corrected before
  the final complete rerun. Live provider accounts and agent HTTP composition
  have not been qualified.

### Milestone 3b5g

- Full gate passed: 325 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and source export checks. The 661 fixture-dependent
  reference tests remain skipped. Log: `.forge/rust-rewrite/milestone-3b5g-final.log`.
- Both model/openai runtime URL variants now use signed model-access tokens,
  preserve request/error ordering and enforce the four-MiB body limit. The body
  model must match the signed claim before a server credential can be opened.
  Session cookies cannot substitute for a run token.
- Stored credential access rechecks active run ownership, live membership,
  workspace/personal visibility, connection/catalog availability and provider
  flags/allowlists. Staging excludes imported/BYOK credentials. Managed access
  retains the source's separate configured-model path and still requires current
  run and membership authority before reading its environment key.
- Native provider forwarding pins custom endpoint addresses, refuses redirects
  and inherited proxies, forwards only reviewed request/response headers and
  preserves exact request bytes. Response bodies stream with backpressure;
  downstream body cancellation drops the upstream reader without a detached pump.
- Twenty-four cases run against the owning source handler and compare status,
  error bodies, headers, credential access, provider dispatch and body bytes.
  Additional checks cover HTTP routing/feature gates, streaming cancellation,
  staging exclusion, private connections and revoked/completed runs.
- Initial gates identified a missing startup-state initializer and an error
  Content-Type difference. Both were corrected before the complete passing gate.
  Live provider requests, runtime execution/coordinator composition and the UI
  still require their respective milestones; readiness remains 503.

### Milestone 3b5h

- Full gate passed: 329 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and source export checks. The 661 fixture-dependent
  reference tests remain skipped. Log: `.forge/rust-rewrite/milestone-3b5h-rerun.log`.
- The EVE adapter implements session delivery, attachment parts, structured
  approval responses, reconnecting from the saved offset and cancellation using
  a persisted cursor after adapter restart. Channel credentials bind the user,
  workspace, run, model and scoped capability credentials; cancellation-only
  credentials cannot be exercised as capability/model credentials.
- NDJSON decoding preserves split UTF-8 characters, repeated provider sequence
  numbers, terminal events and the source's incomplete-tail behavior. Checkpoint
  callbacks finish before events are emitted. Session responses and event lines
  have explicit size bounds, HTTP requests do not inherit proxies or follow
  redirects, and peer identity is requested only for its reviewed origin.
- Source fixtures cover 552 event cases, 14 cursor cases and 25 executions of the
  owning adapter. HTTP acceptance additionally verifies token signatures/binding,
  cancellation, private diagnostic redaction, checkpoints and peer identity.
- The initial gate found the newly added flow fixtures had not been regenerated;
  they were exported before the complete passing rerun. Database coordinator
  integration, the hosted runtime service and live execution remain pending.

### Milestone 3b5i

- Full gate passed: 339 Rust tests, 2,959 enabled reference tests, typechecking,
  formatting, Clippy and export checks. The 661 fixture-dependent reference tests
  remain skipped. Log: `.forge/rust-rewrite/milestone-3b5i-verified.log`.
- Conversation operations now resolve current authority and scope, enforce private
  ownership, and exclude shared loop histories. Local admission rechecks workspace
  policy, monthly budgets, thread state and attachments after storage I/O. One
  active run owns each thread's shared runtime cursor; independent threads retain
  independent execution without a per-user/workspace concurrency cap.
- Local preparation publishes the connection mapping, preference, runtime change,
  run and initial events together. Checkpoint updates are atomic. Ingestion locks
  the run, validates safe payloads and runtime provenance, counts each persisted
  usage event once, and keeps terminal runs terminal on late delivery. Approval
  requests use the canonical ledger; desktop acknowledgements cannot resolve it,
  and replaying a request cannot reopen an already resolved approval.
- The desktop's fixed Codex connection ID now maps to a private workspace/user
  connection without provider credentials. Preference responses preserve the
  client-facing ID. The old fixed ID could not satisfy the existing PostgreSQL
  tenant relationship; unrelated personal connections remain inaccessible.
- Compatibility migration `0075_agent_auto_connection_preference.sql` aligns the
  stale database check with the existing Auto-preference contract. Auto may prefer
  a connection while leaving the model unpinned; foreign keys and tenant checks
  remain enforced. Schema, snapshot, readiness manifest and inventory agree. All
  76 migrations were applied only to disposable local databases, not production.
- Eight source-executed flows and database tests cover lifecycle behavior,
  concurrent retries, ownership, revocation during attachment reads, atomic
  rollback, budgets and recovery publication failure. The deletion journal records
  cancellation but intentionally does not copy new chat content. Initial gates
  exposed visibility/manifest issues and test fixture assumptions; all were fixed
  before the passing rerun. Hosted coordination and HTTP composition are next.

### Milestone 3b5j

- Full gate passed: 348 Rust tests and 2,959 enabled reference tests, plus all
  typechecking, formatting, Clippy and reference-export checks. The 661
  fixture-dependent reference tests remain skipped. Log:
  `.forge/rust-rewrite/milestone-3b5j-rerun.log`.
- Hosted admission refreshes stale model catalogs outside the write transaction,
  then rechecks the catalog, actor, workspace policy, attachments, budget and
  thread ownership together before creating the run. A client model reference
  cannot replace the catalog's provider. Preferences and initial events commit
  with the selected run, and provider execution begins only when the stream is
  consumed.
- Hosted streams persist events and usage atomically, deduplicate usage retries,
  keep terminal states terminal, and reconnect once using the durable cursor.
  Input/output limits and the original stream deadline survive reconnects. Run
  cancellation closes database authority before bounded remote cleanup. Fresh
  membership and session checks precede writes and checkpoints; reconnecting runs
  retain active run-scoped authority until cancellation or completion.
- Approval resolution shares the coordinator transaction and validates the EVE
  request binding before spending the decision. Expiration is committed even when
  resolution returns an error. Completed/cancelled/failed runs cannot be revived.
  Each resolution transfers stream ownership, so an earlier stream cannot publish
  a stale checkpoint or put the resumed run back into waiting. Both approval and
  denial resume the runtime; local decisions remain provider-owned IPC resumes.
- EVE transport instances own their cancellation entry. Superseded streams cannot
  overwrite or remove a newer transport's entry; terminal delivery releases it
  without requiring another consumer poll. Transport diagnostics remain private.
- Ten source-executed hosted flows cover completion, usage, waiting, terminal
  outcomes, one reconnect, reconnect failure and token limits. PostgreSQL and HTTP
  transport tests add duplicate delivery, concurrent admission, cancellation before
  startup, revocation, deadline preservation, unsafe payloads, approval expiry and
  approval/stream races. The initial gate found one lint issue and an inaccurate
  reference catalog label, corrected before the complete rerun.
- HTTP composition, hosted runtime deployment/service implementation, linked loop
  authority and production qualification remain later work. These tests use
  disposable local PostgreSQL and injected provider transports, not live provider
  credentials or deployed production acceptance. A resumed approval phase retains
  the source's separate phase deadline; loop execution's overall deadline is
  reserved for the loop milestone. The EVE protocol still checkpoints before
  event publication as in the source; atomic transport-cursor/event recovery needs
  qualification before any production claim of lossless replay.

### Milestone 3b5k

- Full gate passed on its first run: 354 Rust tests, 2,959 enabled reference tests,
  typechecking, formatting, Clippy and export checks; 661 reference tests remain
  skipped. Log: `.forge/rust-rewrite/milestone-3b5k-initial.log`.
- The Rust router now hosts session-authenticated agent conversation, model
  connection, local runtime, approval and artifact endpoints. JSON responses are
  non-cacheable; mutation origins must match the configured application origin.
  Feature gates run before authentication. Request bodies are bounded to 16 MiB,
  unknown path suffixes are rejected, and internal diagnostics are never returned
  as HTTP errors.
- Desktop callbacks need both a current signed session and a valid token for the
  requested run. Missing token configuration is rejected before run creation.
  Checkpoint and event ingestion use the coordinator's live authority checks;
  local read tools also use run-scoped live authority, so cancellation immediately
  stops further tool calls even while the signed token remains unexpired.
- Server-sent event bodies preserve sequence IDs, event names and public JSON,
  reauthorize before every emission and report a generic transport error on
  failure. Pull-based streaming retains backpressure and dropping the response
  drops its iterator. Artifact downloads verify grants before and after byte I/O
  and use the existing inert attachment renderer with sandbox and nosniff headers.
- HTTP acceptance tests exercise session/origin and feature boundaries, local
  token binding, checkpoint/usage retries, tool cancellation, streaming revocation,
  model refresh/test/delete, preferences, local approval responses and private
  artifact downloads. Coordinator and file acceptance suites cover the underlying
  transaction and tenant boundaries.
- Capability-token HTTP, admin diagnostics and startup configuration are the next
  integration slice. Main has not yet composed these injected HTTP services; the
  product readiness endpoint remains unavailable, and no server or deployment was
  started for this milestone.

### Milestone 3b5l

- Full milestone gate passed: 360 Rust tests and 2,959 enabled TypeScript tests;
  661 reference tests across 34 files remain skipped. Formatting, Clippy, source
  contract checks and TypeScript typechecking passed. Log:
  `.forge/rust-rewrite/milestone-3b5l-rerun.log`.

- Capability HTTP accepts only the capability token audience and exact run,
  workspace and capability bindings. It never falls back to a session, and the
  canonical gateway checks current run/member/target authority before execution.
  Write-tool feature checks apply to decoded capability names. Missing credentials,
  rejected requests and structured gateway failures preserve the reference HTTP
  status families without exposing upstream bodies or credentials.
- Administrator diagnostics aggregate run states, routing, usage, approval and
  tool outcomes, latency percentiles, sandbox activity and reconnects. Queries
  require current workspace administrator authority and project only the two event
  payload fields needed for aggregation. Prompts, tool arguments, actor IDs and
  credentials do not appear in the response. Nine source-executed datasets cover
  empty and mixed populations, absent measurements, repeated reconnects and
  percentile boundaries.
- Server startup now composes the agent coordinator, current model registry,
  approved capability gateway, private file services and EVE adapter from explicit
  configuration. Provider/capability allowlists and feature flags reach their owning
  services. Model proxy and conversation setup share connection configuration.
  The fixture runtime is selected only by the existing explicit fixture flag and
  cannot substitute for staging/preview execution.
- Runtime peer identity is restricted to the repository's reviewed staging peer
  or the unique Vercel-injected preview branch. Missing, ambiguous or unrelated
  peers fail closed. The native identity adapter reads a rotating token file on
  each request, with a bounded read, or uses an explicitly provided environment
  token. It never treats a caller-supplied HTTP header as trusted platform context.
  Vercel's Node request-context/interactive refresh integration is not implemented;
  hosted Rust deployment must supply a rotating file or valid environment identity
  and pass separate deployment acceptance. The broader preview environment and
  native hosting configuration remain part of deployment qualification.
- Initial verification found whole-number JSON formatting differences in diagnostic
  rates and invalid version/timestamp assumptions in two HTTP test fixtures. The
  implementation formatting and fixtures were corrected before the complete rerun.
  The hosted runtime service itself, linked loop authority, retention scheduling,
  Rust UI/macOS host and production cutover remain outstanding.

### Milestone 3b5m

- Full milestone gate passed: 370 Rust tests and 2,959 enabled TypeScript tests;
  661 reference tests across 34 files remain skipped. Formatting, Clippy, source
  contract checks and TypeScript typechecking passed. Initial runs caught a crate
  visibility error and fixture executable discovery after environment clearing;
  both were corrected before the complete passing rerun. Log:
  `.forge/rust-rewrite/milestone-3b5m-rerun2.log`.

- Added the native `forge-agent-runtime` crate for runtime-side orchestration.
  Channel authentication preserves the source issuer/audience, schema, correlation
  fallback and nested run-scoped credentials. Credentials have no debug/serialization
  implementation and never enter sandbox files. Seventy-one source-executed channel
  cases cover malformed, missing, expired, future and wrong-audience claims.
- Capability callbacks retain run/workspace/correlation binding, encoded capability
  paths, version and idempotency keys. Peer identity is acquired only after checking
  the configured destination. Redirects are rejected, response reads are bounded to
  4 MiB and failures expose a constant message without upstream private bodies.
- Pure code/file/manifest contracts live in the shared core crate. Thirty code and
  nine manifest fixtures compare to the existing Zod contracts. Native orchestration
  supports JavaScript, TypeScript and shell, validates aggregate UTF-8 file size,
  limits output, and removes per-execution files on success, errors, cancellation,
  timeout and dropped consumers. One deadline covers writes, all replay passes and
  callbacks; cleanup has its own bounded attempt.
- Program execution retains declared capability versions, deterministic replay,
  nested input comparison, call order and idempotency propagation. Nine source-run
  flows compare outcomes, callback requests and persisted replay state. A test-only
  Node adapter executes repository-owned fixture programs to verify the actual
  JavaScript payload and replay divergence; it is unavailable in production.
- Intentional strengthening: the trusted Rust process enforces per-capability and
  total call budgets, mandatory write idempotency, bounded marker output and a
  4 MiB replay-state ceiling. Sandbox code can forge stdout or modify its runner,
  so its own checks cannot authorize additional callbacks. The canonical app gateway
  remains responsible for live target authority and single-use write approval.
- The JavaScript runner is a payload for the supported sandbox language; application
  authentication, callback transport, deadlines and orchestration are Rust. A
  production isolated sandbox adapter, model execution/session HTTP service,
  retention scheduling and linked-loop execution remain outstanding. This crate
  does not launch an agent service or provide a host-process execution fallback.

### Milestone 3b5n

- Full milestone gate passed: 377 Rust tests and 2,959 enabled TypeScript tests;
  661 reference tests across 34 files remain skipped. Formatting, Clippy, source
  contract checks and TypeScript typechecking passed. The SDK comparison caught a
  duplicate JSON/gzip Content-Type header; the upload transport was corrected before
  the complete passing rerun. Log: `.forge/rust-rewrite/milestone-3b5n-rerun.log`.

- Added a native Vercel Sandbox adapter using the v2 protocol in the installed EVE
  0.31.0 dependency. An executable SDK fixture captures creation, network policy,
  command streaming, compressed file upload, removal and shutdown requests. The
  Rust acceptance fixture compares the SDK requests and results, including file
  path interpretation and byte-preserving UTF-8 stdout/stderr.
- Provider credentials are obtained for each API request and sent only to the
  fixed Vercel API origin. No provider, application, database, model or capability
  credentials are passed as sandbox environment variables or file contents.
  Redirects are rejected; upstream error bodies never become tool error messages.
- Resources are named before creation and have an explicit provider lifetime capped
  at 30 minutes. Creation requests deny network access immediately and require the
  provider to acknowledge that policy before a fixed bootstrap command can run.
  Bootstrap checks bash/Node and creates the workspace; authored commands have no
  elevated-permission flag. File paths remain relative to the workspace and uploads
  use bounded gzip/tar archives with no host file reads.
- Command streams validate session/command identity, require a terminal exit code,
  preserve UTF-8 across network chunks and enforce line, wire and combined output
  bounds while reading. An interrupted or invalid stream revokes the handle before
  requesting remote shutdown. Operations serialize within a sandbox; subsequent
  commands cannot use a revoked resource. Explicit shutdown can retry a failed
  provider request, while successful shutdown is idempotent.
- Dropped/ambiguous creation attempts reconcile by their preallocated name without
  resuming stopped resources. This is a bounded best-effort cleanup: if the provider
  is unavailable or creation becomes visible after reconciliation, its configured
  lifetime remains the final bound. Dropping a command or handle schedules shutdown;
  callers can await `shutdown` for the provider acknowledgement. These are not claims
  of instantaneous remote termination during a network outage.
- No live Vercel resource was created. Provider-backed acceptance, durable sandbox
  reconnect/resume, Docker/microsandbox adapters, runtime model/session execution,
  background services and the Rust UI/macOS host remain outstanding. The reference
  app and deployed service continue to use their original paths.

### Milestone 3b5o

- Full milestone gate passed on the first run: 383 Rust tests and 2,959 enabled
  TypeScript tests; 661 reference tests across 34 files remain skipped. Formatting,
  Clippy, source contract checks and TypeScript typechecking passed. Log:
  `.forge/rust-rewrite/milestone-3b5o-initial.log`.

- The seven authored tools now have native input validation, dispatch and exported
  model-facing descriptions/JSON schemas. Schemas are generated from the actual
  TypeScript definitions and checked for drift by the full gate. Thirty-eight
  source-executed cases compare normalization, unknown-field behavior, defaults,
  approval requirements and locale-ordered input fingerprints.
- Runtime tool validation preserves the authored boundary before the independently
  stricter application capability boundary. Team lookup and update tools, for
  example, retain their source normalization instead of silently substituting the
  application's broader team-settings schema. The application remains responsible
  for canonical team validation and current target authority.
- Preparation records an immutable normalized input fingerprint. Pending and denied
  writes produce no callback or sandbox effects; resolved approvals must bind the
  current run, tool name and input fingerprint. Feature gates are checked again at
  dispatch. Runtime approval does not grant database authority: the existing gateway
  still requires its canonical approval ledger and live run/member checks.
- Team writes retain `eve:<run>:teams.update:<hash>` idempotency keys. Reads and
  artifact creation use the existing run-scoped capability transport; code and
  program execution require an explicitly injected isolated sandbox. Callback
  cancellation drops pending transport work. Required public result fields are
  validated and extra fields are stripped before returning tool results to models.
  Artifact results additionally retain the app capability's ISO-date/checksum
  validation rather than accepting arbitrary malformed provider metadata.
- The native provider/model loop, durable runtime sessions and HTTP execution
  service are still outstanding. This milestone does not connect the authored tools
  to live model generation or change the deployed agent service.

### Milestone 3b5p

- Full milestone gate passed after correcting the rich-tool-result representation
  for OpenAI Responses and test lint findings: 385 Rust tests and 2,959 enabled
  TypeScript tests. The reference suite still skips 661 tests across 34 files.
  Formatting, Clippy, source contract checks and TypeScript typechecking passed.
  Log: `.forge/rust-rewrite/milestone-3b5p-rerun.log`.
- Native request construction now covers OpenAI Responses, OpenAI-compatible Chat
  Completions and Anthropic Messages. The verified channel selects the protocol
  and model. Conversation fields cannot override that identity. Requests preserve
  authored function schemas, tool results and denials, system-role differences,
  consecutive message handling, inline image/PDF attachments and model token caps.
- 216 requests are compared with requests generated by the installed provider SDKs
  through an injected local fetch. Fixtures include defaults and explicit limits,
  error results, rich results, provider reasoning metadata and missing filenames.
  No provider was called and no live credentials were used.
- Unsupported roles, malformed tools, remote file references and excessive request
  sizes fail closed. This is the conversation subset used by Forge's authored tools;
  provider built-in tools, arbitrary provider options, remote attachment retrieval,
  prompt-cache controls and mid-conversation Anthropic system overrides are not
  implemented. Source Forge does not pass its selected reasoning-effort field into
  these SDK calls, and this request milestone preserves that behavior.
- Provider streaming, the native turn loop and durable runtime service are still
  outstanding. Request compatibility alone does not qualify live agent execution.

### Milestone 3b5q

- Full milestone gate passed after fixing one lint finding and tightening optional
  identity-field validation: 397 Rust tests and 2,959 enabled TypeScript tests.
  Formatting, Clippy, source contracts and typechecking passed; 661 reference tests
  across 34 files remain skipped. Log: `.forge/rust-rewrite/milestone-3b5q-rerun.log`.
- Native model transport uses the configured application proxy, the verified
  channel's nested model-access token and optional exact-origin peer identity.
  Request paths and model selection are derived internally. Redirects, proxy
  environment variables, wrong response media types and upstream error bodies
  cannot redirect or disclose those credentials. No live model provider was called.
- Incremental SSE decoding handles UTF-8 split across network chunks, BOMs,
  multiline data, CR/LF/CRLF boundaries and comments. Event, aggregate stream,
  content and tool-count bounds apply while reading. Truncated frames, malformed
  input and provider errors fail closed. A failed parser cannot later be resumed
  into a successful completion.
- OpenAI Responses, compatible Chat Completions and Anthropic Messages are
  interpreted into conversation content, incremental text/reasoning/tool input,
  completion reasons and aggregate usage. Twenty-three streams executed through
  the installed provider SDKs compare text, reasoning, parallel/empty tool calls,
  output limits, unknown usage, cache counters and Anthropic iteration/fallback
  accounting. Parser tests separately cover identity changes, duplicate blocks,
  invalid counters, unregistered provider execution and incomplete arguments.
- Tool calls become available only after a terminal response with complete JSON
  arguments. Incomplete calls at an output limit are omitted while preserving
  usage. Anthropic requires its message-stop boundary; compatible Chat accepts
  EOF after an explicit finish reason, including providers that omit `[DONE]`.
  Unknown provider-built-in tool types remain unsupported rather than executing
  through a broader authority than the authored tool dispatcher.
- The original deadline and cancellation cover identity acquisition, HTTP work
  and downstream event persistence. Awaited event delivery supplies backpressure;
  a failed sink stops generation. Isolated HTTP fixtures cover all three protocols,
  fragmented Unicode, credential headers, redirects, stalls and cancellation.
- The turn engine, durable runtime sessions, framework built-ins/context compaction
  and live provider qualification remain outstanding. The existing EVE runtime
  includes those framework behaviors in addition to Forge's seven authored tools;
  the rewrite's remaining runtime scope must account for them explicitly.

### Milestone 3b5r

- Full milestone gate passed after fixing a test lock held across an await:
  408 Rust tests and 2,959 enabled TypeScript tests. Formatting, Clippy, source
  contract checks and typechecking passed; 661 reference tests across 34 files
  remain skipped. Log: `.forge/rust-rewrite/milestone-3b5r-rerun.log`.
- The native authored-tool engine now performs model/tool/model turns, records
  normalized tool input and results in conversation history, emits compatible
  Forge-consumed EVE events, handles invalid tools as model-visible failures,
  and continues after denied writes. The existing authored instructions remain
  the source; model requests receive all seven authored tool definitions.
- Continuations bind user, workspace, run, provider and model, include no channel,
  capability or model-access credentials, and validate pending input fingerprints.
  Restore adopts the current deployment's instructions while preserving history.
  Approval decisions match an exact persisted request and are rechecked by the
  tool executor; the application gateway still owns live approval authority.
- A revision-checked journal interface checkpoints model output before dispatch,
  reserves each tool invocation before effects, and commits each result before
  continuing. Stream output uses the same revision fence and awaited persistence.
  The owning adapter must additionally enforce worker ownership and supply the
  original deadline; the interface alone is not durable storage.
- Completed results survive a lost commit acknowledgement without repeating the
  tool. Interrupted reads and canonical idempotent team updates can be retried.
  Unreceipted artifact/code/program work instead fails for reconciliation; this
  avoids claiming exactly-once effects when a remote outcome is unknown. A stale
  worker cannot start another model step, and changed pending input cannot resume.
- Input/output counters stop the next model step at the configured limits, and
  each model request caps output at the remaining allowance. Unknown provider
  usage stays unknown at the transport boundary; the original wall deadline still
  bounds the turn. Cancellation and persistence failures prevent later tools.
- In addition to fault-injected journal tests, a complete native HTTP model →
  capability → model turn passes for Responses, compatible Chat and Anthropic.
  These use isolated local HTTP fixtures, verify credential separation, preserve
  tool-result history and strip private extra callback fields. No real provider
  or production workspace was used.
- Durable journal/session adapters, runtime HTTP hosting, reconciliation UX,
  framework built-ins/compaction, sandbox resume/local backends and deployment
  qualification remain outstanding. This milestone implements the turn mechanism
  and its persistence contract, not the complete replacement runtime service.


### Milestone 3b5s

- Full milestone gate passed: 416 Rust tests and 2,959 enabled TypeScript tests.
  Formatting, Clippy, source contracts and typechecking passed; 661 reference
  tests across 34 files remain skipped. Log:
  `.forge/rust-rewrite/milestone-3b5s-initial.log`.
- A private PostgreSQL journal now stores run-bound continuations and ordered
  events atomically. Installation is explicit, serialized and checks the schema
  digest. Request operations never run DDL; the existing 76 application migrations
  remain unchanged. The acceptance harness provisions a fourth disposable local
  database solely for runtime storage.
- Admission binds the initial conversation, principal, workspace, run, model and
  original deadline. Repeating the same admission is safe; changing its input or
  crossing ownership boundaries fails. Stored continuations contain no runtime,
  model or capability credentials.
- Worker leases use database time, expiring ownership and monotonically increasing
  epochs. Revision checks, event appends and lease validation share a transaction;
  another check before commit rejects work whose lease expired during database
  processing. An approval handler can claim a durably parked run immediately.
- Event IDs and indices survive reconnects. Reads have count and byte bounds;
  journal storage has a per-run quota with reserved cancellation capacity.
  Cancellation is idempotent and revokes worker ownership, including when ordinary
  events have exhausted their quota or the original execution deadline has elapsed.
- Eight PostgreSQL acceptance tests cover concurrent admission/claims, expiry,
  stale workers, atomic rollback under injected database errors, replay, large
  Unicode/deep JSON, cancellation at quota and complete approval continuation
  across separate store handles. A delayed database trigger verifies rollback
  after lease expiry. No production database or provider was used.
- Runtime HTTP hosting, worker supervision/heartbeat, multi-turn history,
  reconciliation UX, framework built-ins/compaction, sandbox resume/local backends
  and deployment qualification remain outstanding.


### Milestone 3b5t

- Full milestone gate passed after updating the prior rejection-only approval
  replay assertion for durable idempotency: 424 Rust tests and 2,959 enabled
  TypeScript tests. Formatting, Clippy, source contracts and typechecking passed;
  661 reference tests across 34 files remain skipped. Log:
  `.forge/rust-rewrite/milestone-3b5t-rerun.log`.
- A worker attempt acquires its run lease before creating resources, renews it
  while both resource setup and model/tool work are pending, and drops execution
  on renewal failure, shutdown, persisted cancellation or deadline. Normal exit
  releases ownership; aborts also attempt bounded release, with lease expiry as
  the fallback. No detached model/tool future survives a dropped worker attempt.
- Signed credential expiration is retained separately from source-compatible
  claims and remains memory-only. Native workers require bounded credentials and
  stop at the earlier of credential expiry and the persisted original run
  deadline. Recovery requires a fresh authenticated owner request; this does not
  implement a background credential minting or recovery scheduler.
- Approval decisions now have persistent request/decision receipts. Repeating an
  identical decision after a lost acknowledgement or after completion is a no-op;
  changing that decision or submitting a stale request fails before execution.
  The engine's fault-injected acknowledgement test covers both approval and denial.
- Eight worker acceptance tests cover long resource setup/model calls, competing
  workers, cancellation through another store, task abortion and recovery,
  shutdown, superseded ownership, silent-work deadlines, credential expiry and
  approval replay after completion. Journal tests additionally reject a lease
  whose acquisition transaction itself outlives its TTL.
- These are supervised worker primitives, not an HTTP service or a deployed
  replacement runtime. Hosting/task ownership, multi-turn conversations, built-ins,
  compaction, sandbox continuity and application integration remain outstanding.


### Milestone 3b5u

- Full milestone gate passed after correcting an overly narrow future-deadline
  test fixture: 433 Rust tests and 2,959 enabled TypeScript tests. Formatting,
  Clippy, source contracts and typechecking passed; 661 reference tests across
  34 files remain skipped. Log: `.forge/rust-rewrite/milestone-3b5u-rerun.log`.
- The native runtime now has an HTTP executable and a bounded process-owned
  worker registry. Readers have separate capacity limits; dropping a stream does
  not drop its worker. Wakeups arriving as a parked worker exits are coalesced
  under the registry lock. Graceful shutdown stops workers, releases leases and
  closes readers without permanently cancelling the saved runs.
- Signed, run-bound service channels protect admission, status, recovery,
  cancellation, approval delivery and event replay. JSON bodies are bounded,
  admission/resume fields are closed, request processing has a timeout, and
  responses disable caching. Private prompts and credentials are absent from
  status responses. Streaming readers recheck credential expiration.
- Approval delivery atomically records the decision and revokes the parked
  worker's epoch before acknowledging it. Capacity/shutdown failures after that
  commit return a retryable response; repeating the decision can wake a new host
  without repeating the approved write. Tests exercise this delivery failure,
  concurrent retries, scope mismatches, stream disconnect, capacity exhaustion,
  process shutdown/recovery, credential expiry and ordered event replay.
- `forge-agent-runtime migrate` explicitly installs/verifies the private schema;
  `serve` only verifies it. Configuration uses `FORGE_RUST_RUNTIME_DATABASE_URL`,
  `FORGE_AGENT_CHANNEL_SECRET` and `FORGE_APP_ORIGIN`. The listener defaults to
  `127.0.0.1:3101` (`FORGE_RUST_RUNTIME_BIND` overrides it). No environment file is
  loaded. A subprocess acceptance test installs the disposable schema and checks
  the actual compiled server's loopback health endpoints.
- Code mode requires an explicit isolated backend. The supported configuration
  is `FORGE_RUST_RUNTIME_SANDBOX=vercel` with `VERCEL_TEAM_ID`, `VERCEL_PROJECT_ID`
  and a configured `VERCEL_OIDC_TOKEN_FILE` or `VERCEL_OIDC_TOKEN`. Otherwise set
  `FORGE_FEATURE_AGENT_CODE_MODE=false` for authored capability-only execution.
  Sandbox creation is lazy within a leased worker. Optional platform identity for
  callbacks requires an exact `FORGE_RUST_RUNTIME_PEER_ORIGIN`; credentials cannot
  be sent to a different origin. No live provider was contacted.
- The private protocol is `/native/v1/runs/{run}`: POST admits `{message,deadline}`,
  GET returns status; POST subpaths `resume`, `recover`, `cancel` control the run.
  `resume` accepts `{requestId,approved}`. GET `events` and `stream` accept `after`
  and `limit`; stream frames contain `{index,event}`, then terminal `{status}` or
  an explicit `{error}`. Events retain their journal IDs and indices across reads.
- This first native admission accepts text for one run. It is not EVE's HTTP API;
  multi-turn conversations, resolved attachments and the application runtime
  adapter remain outstanding, along with framework built-ins/compaction, sandbox
  continuity and deployment qualification. `/ready` deliberately returns 503.


### Milestone 3b5v

- Full milestone gate passed: 440 Rust tests and 2,959 enabled TypeScript tests.
  Formatting, Clippy, source contracts and typechecking passed; 661 reference
  tests across 34 files remain skipped. Log:
  `.forge/rust-rewrite/milestone-3b5v-initial.log`.
- Private runtime conversations now bind the application's thread ID to one
  principal/workspace and serialize admission against an exact previous run.
  Concurrent sibling submissions cannot both advance the conversation. Identical
  admission retries return the saved run, including after later turns, without
  rewinding the latest-run pointer or rebuilding already accepted history.
- Each new run inherits the parent's materialized messages and tool results and
  receives fresh usage counters, pending actions and approval receipts. Only a
  completed, failed or explicitly cancelled parent can be continued. Provider
  item references and hidden reasoning/signatures are omitted between runs so a
  different provider or model connection cannot reuse inaccessible cached items.
- Interrupted tool steps preserve completed results, mark calls with unknown
  outcomes explicitly and mark unstarted calls as unexecuted. No parent tool or
  approval is automatically resumed in the child. Reconciliation UX remains
  separate work; these history records do not claim that an unknown remote effect
  failed or never occurred.
- Native admission now optionally accepts `conversationId`, `previousRunId` and
  `attachments`. Attachments contain application-authorized inline bytes as
  `{name,contentType,contentBase64}`; remote URLs and arbitrary supplied history
  are not accepted. Base64, count, filename and provider message bounds apply.
  The existing four-MiB request/model envelope remains a limit; context compaction
  and larger attachment strategies are still outstanding.
- The private schema has an explicit second migration, with prefix/digest checks
  and transactional upgrades. Tests upgrade an isolated v1 database containing a
  saved run, reject altered migration digests and retain inherited history after
  an ancestor is removed. The application's original 76 migrations are unchanged.
- Six PostgreSQL conversation tests and an HTTP continuation/attachment test cover
  provider switching, concurrent admission, ownership, active-parent rejection,
  interrupted calls, old admission replay and schema upgrade. No real model or
  production database was used. Application/native-runtime integration, existing
  EVE conversation migration, framework built-ins, compaction, private runtime
  retention and sandbox continuity remain outstanding; readiness remains 503.


### Milestone 3b5w

- Full milestone gate passed: 449 Rust tests and 2,959 enabled TypeScript tests.
  Formatting, Clippy, source contracts and typechecking passed; 661 reference
  tests across 34 files remain skipped. Log:
  `.forge/rust-rewrite/milestone-3b5w-verified.log`.
- The application can opt into the private native service with
  `FORGE_RUST_AGENT_TRANSPORT=native` and `FORGE_NATIVE_AGENT_RUNTIME_URL`.
  The default remains the EVE transport. Existing channel authentication,
  callback tokens and exact-origin platform identity protect native requests.
- Versioned native conversation cursors bind the thread, current/previous run,
  original deadline and next event index. Admission, approval delivery and
  recovery retry lost acknowledgements. Event positions advance only after the
  coordinator has received the normalized events, so interrupted delivery can
  replay stable source IDs without skipping application events.
- Approval transport retries resend the same durable decision. If recovery
  ultimately fails, the coordinator cancels native work before ending the public
  run. The original persisted run deadline survives approval waits and recovery.
  Reconnecting to a parked run restores waiting status without issuing a second
  approval request. Cancellation also works after the original reader is gone.
- Switching between native and EVE cursors fails explicitly before starting a
  replacement conversation; importing existing EVE model context remains work.
  Native streams reject gaps, foreign turns, invalid UTF-8, truncated/missing
  terminal frames, incorrect content types and oversized lines.
- Acceptance tests exercise the real private HTTP host, durable PostgreSQL
  journal and application HTTP/SSE path, including two successive conversation
  turns, approval replay, cancellation and acknowledgement failures. Providers
  are local fixtures; no live model or production database was used. Framework
  built-ins, compaction, sandbox continuity, private runtime retention and
  deployment qualification remain outstanding; readiness remains 503.


### Milestone 3b5x

- Full milestone gate passed after correcting a test lock lifetime: 457 Rust
  tests and 2,959 enabled TypeScript tests. Formatting, Clippy, source contracts
  and typechecking passed; 661 reference tests across 34 files remain skipped.
  Log: `.forge/rust-rewrite/milestone-3b5x-rerun.log`.
- Native implementations now cover the default sandbox `bash`, `read_file`,
  `write_file`, `glob` and `grep` contracts. The installed SDK supplies 46 schema
  cases and 22 execution scenarios, including exact generated search commands,
  home-directory paths, missing/binary files, output truncation, search fallbacks
  and retrying an unsuccessful ripgrep probe. The full gate checks these source
  fixtures for drift.
- File reads produce source-compatible line numbers, offsets and bounded output.
  Existing-file writes require a matching SHA-256/byte-length read stamp; changed
  files must be read again. Stamps are serializable, bounded and tied to a sandbox
  identity, and can be cleared on context compaction. Failed/cancelled operations
  do not publish new overwrite permission.
- The Vercel transport reads bounded binary response streams and writes rooted
  tar archives entirely inside the isolated sandbox. File preflights pass paths
  as positional arguments; no model-provided path or command executes on the
  host. Cancellation drops the active operation and revokes its sandbox.
  HTTP fixtures cover unavailable files, provider errors, redirects, wrong media
  types, oversized streams, non-regular files and silent-stream interruption.
- Native operational bounds include two-MiB files, four-MiB tool input, 4,096
  tracked read stamps, and the existing 128-KiB raw command-output ceiling.
  The SDK's 50-KiB presentation limit applies within that command envelope;
  arbitrary larger shell output is still rejected by the transport. Invalid
  half-surrogate UTF-16 cuts become replacement characters in native UTF-8.
- These tools are not yet advertised to native models: durable sandbox ownership
  and atomic engine/file-state integration must be connected first. Other default
  tools, compaction, sandbox continuity, private runtime retention and deployment
  qualification remain outstanding. No provider or production service was used.


### Milestone 3b5y

- Full milestone gate passed: 464 Rust tests and 2,959 enabled TypeScript tests.
  Formatting, Clippy, source contracts and typechecking passed; 661 reference
  tests across 34 files remain skipped. Log:
  `.forge/rust-rewrite/milestone-3b5y-verified.log`.
- The isolated transport can open a persistent workspace by a stable, journaled
  UUID. A separate creation-intent flag permits initial creation or recovery of
  an unacknowledged creation. Established missing workspaces and expired/missing
  snapshots fail without replacing the files with an empty environment.
- Replacement first validates the named resource, stops the previous provider
  session and waits through snapshotting. It then resumes the exact saved
  snapshot into a different session ID. Cleanup from an older worker addresses
  only that old session, so it cannot stop the replacement. This uses the pinned
  SDK's v2 named-sandbox protocol; Vercel's [persistent sandbox documentation](https://vercel.com/docs/sandbox/concepts/persistent-sandboxes)
  and [snapshot documentation](https://vercel.com/docs/sandbox/concepts/snapshots)
  confirm that resuming restores the saved filesystem into a new session.
- Every created/resumed workspace acknowledges denied network access before
  bootstrap or authored execution. Names, ownership tags, persistence, session
  identity and bounded snapshot retention are checked. The caller must choose a
  retention duration between one minute and 30 days; only the latest snapshot is
  retained. Provider snapshot expiration is measured from last use, not an
  absolute deletion deadline for the conversation or private journal.
- Lost create/stop/resume acknowledgements and interrupted recovery remain
  discoverable by the saved name. Durable creation never schedules detached
  cleanup by name, which could otherwise target a newer worker's session;
  unknown outcomes are bounded by the provider session lifetime. Opening and
  stop/snapshot polling also have bounded deadlines.
- Seven acceptance tests use an HTTP provider fixture with separate files for
  each VM and saved snapshot. They cover restored files, stale cleanup, missing
  workspaces, unavailable snapshots, incorrect ownership/policy/retention,
  mismatched snapshot/session identity and ambiguous or aborted requests. No live
  sandbox or production service was used.
- Engine checkpointing, conversation inheritance and configuration must still
  connect these APIs before default framework tools are exposed to models.
  Local sandbox backends, remaining framework tools, compaction, private runtime
  retention and deployment qualification remain outstanding.


### Milestone 3b5z

- Full milestone gate passed: 472 Rust tests and 2,959 enabled TypeScript tests.
  Formatting, Clippy, source contracts and typechecking passed; 661 reference
  tests across 34 files remain skipped. Log:
  `.forge/rust-rewrite/milestone-3b5z-initial.log`.
- With an explicit persistent sandbox backend, the native engine now advertises
  and executes `bash`, `read_file`, `write_file`, `glob` and `grep`. Authored code
  and program tools use the same workspace. Capability-only runs allocate no
  sandbox; denied program approvals also allocate none.
- A private workspace UUID is recorded in the admitted run before provider IO.
  Successful provisioning is checkpointed before any model-authored workspace
  operation. Ambiguous provisioning receipts require an authoritative reload;
  an established workspace is never reopened with permission to create anew.
- File read stamps and tool results commit in the same revision. Interrupted
  reads/searches may resume; unconfirmed shell/file-write dispatches require
  reconciliation instead of automatic replay. A replaced engine preserves read
  permission only for the same logical workspace and unchanged file contents.
- Conversation admission inherits the parent's workspace and file state under
  the existing ownership/previous-run lock, including from cancelled parents.
  New conversations receive a different key. Existing private snapshots without
  the new fields remain readable; no application or private SQL migration is
  needed. Fresh standalone admissions reject pre-provisioned resource state.
- The configured factory now uses persistent Vercel workspaces. Optional
  `FORGE_RUST_RUNTIME_SANDBOX_RETENTION_MS` defaults to 30 days and accepts one
  minute through 30 days, measured by the provider from snapshot last use.
  Resource acquisition remains lazy inside a leased worker and credentials
  remain outside the VM. Native limits still include 8-KiB shell commands,
  128-KiB raw command output and two-MiB file reads/writes.
- Seven engine acceptance tests cover model/file turns, approval pauses,
  checkpoint failures before/after acknowledgement, interrupted tool recovery,
  lazy allocation, shared code/file state and invalid private continuations.
  PostgreSQL acceptance additionally verifies conversation resource inheritance,
  provider switching, idempotent admission and isolation between conversations.
  No real model, sandbox or production service was used.
- The other enabled framework tools, context compaction, local sandbox backends,
  private runtime retention/reconciliation, existing EVE conversation migration
  and live deployment qualification remain outstanding. Readiness remains 503.


### Milestone 3b5aa

- Full milestone gate passed: 477 Rust tests and 2,959 enabled TypeScript tests.
  Formatting, Clippy, source contracts and typechecking passed; 661 reference
  tests across 34 files remain skipped. Log:
  `.forge/rust-rewrite/milestone-3b5aa-initial.log`.

- The native engine always offers the source framework's `todo` tool. Full-list
  replacements and their tool receipts commit atomically; reads return the
  stored list and status counts. This local operation allocates no sandbox and
  can recover from either a rejected commit or a lost acknowledgement without
  duplicate receipts or repeating the completed model step.
- Completed and cancelled conversations inherit their own task list together
  with their workspace and file read stamps. New conversations start empty.
  Legacy private snapshots default to an empty list; malformed stored items and
  nonempty fresh standalone admissions are rejected. No SQL migration is needed.
- The pure compaction planner reproduces token estimates, recent-message
  selection, tool/result boundaries, older tool-output reduction, previous
  checkpoints, summary transcript rendering and resumption guards. If a summary
  still exceeds the target, it reduces the recent window and requests another
  summary. At a zero-size recent window it retains the source's final fallback,
  which can still exceed the token target.
- Fixtures execute the pinned SDK's task-list functions and compaction harness
  with a mocked summary function: 12 input cases, five task-list transitions,
  56 token estimates, 48 rendered prompts and 33 compaction scenarios. They cover
  file stubs, Unicode/whitespace, hidden reasoning, forced compaction and repeated
  summary attempts. Their drift check now runs in the full milestone gate.
- Pure planning does not yet make running conversations compact automatically.
  The next integration must checkpoint summary generation, preserve task lists,
  clear file read permissions after compaction and use the current run's model
  authority and deadline. Model/provider calls and production were not used.


### Milestone 3b5ab

- Full milestone gate passed: 483 Rust tests and 2,959 enabled TypeScript tests.
  Formatting, Clippy, source contracts and typechecking passed; 661 reference
  tests across 34 files remain skipped. Log:
  `.forge/rust-rewrite/milestone-3b5ab-initial.log`.

- The engine now automatically compacts settled conversation history using the
  pinned harness's default 100,000-token threshold and recent-message window.
  It combines the latest reported input usage with estimates for newly appended
  messages; fresh admitted turns start from a fresh estimate. Model-specific
  context-window catalogs are not introduced by this milestone.
- A private `compacting` phase records the selected compaction configuration
  before summary generation. Each summary request obtains a new journal revision.
  A restored worker resumes that phase using the stored configuration, while a
  committed summary resumes model generation without summarizing it again.
  Interrupted summaries may be regenerated; they execute no authored tools.
- Context replacement, task-list preservation, removal of stale file read stamps
  and the completion receipt commit together. The original system instructions
  remain separate. Stored checkpoint strings are converted to provider content
  parts at the model boundary, retaining their checkpoint identity in history.
- Summaries use the run-bound model proxy, cancellation signal and original
  deadline. Their stream is private, with no assistant text or tool effects
  published. Failed, empty, truncated or tool-calling summary responses retain
  the original history and fail the turn. This deliberately rejects unusable
  summaries instead of installing an incomplete checkpoint.
- Summary requests follow the installed SDK's temperature-zero behavior,
  including its omission for reasoning/search models and newer Claude families.
  Twenty-eight additional captured SDK requests verify these rules. As in the
  source harness, summary usage is separate from ordinary step totals; complete
  cost/allowance accounting remains an outstanding runtime milestone.
- Explicit private schema migration 3 expands the active-run recovery index to
  include compaction. Existing migrations remain immutable; request paths run
  no DDL. PostgreSQL acceptance checks phase recovery, ownership replacement,
  stale summary completion rejection and persisted checkpoint history.
- Engine acceptance covers failures before and after each compaction commit,
  cancellation, deadline expiry, older-output reduction without a model call,
  private summary streams, malformed continuations and unusable summaries.
  All model calls use local fixtures; no real provider or production service was
  contacted. Other framework tools, session-budget continuation, runtime cleanup,
  existing EVE conversation import and live qualification remain outstanding.


### Milestone 3b5ac

- Full milestone gate passed: 488 Rust tests and 2,959 enabled TypeScript tests.
  Formatting, Clippy, source contracts and typechecking passed; 661 reference
  tests across 34 files remain skipped. An initial fixture field-name error was
  corrected before the complete rerun. Log:
  `.forge/rust-rewrite/milestone-3b5ac-verified.log`.

- Native tool inputs and results can exceed the application's 128-KiB inline
  event limit, particularly file writes and large task lists. The application
  adapter now projects only the display copy of oversized or sensitive tool
  data to an explicit omission notice. The full input, output and conversation
  remain in the private runtime journal; filesystem operations receive the
  original contents. Public event IDs and call IDs remain stable across replay.
  Overlong or noncanonical source receipt IDs get a stable digest-based public
  ID; complete provider call bindings remain unchanged.
- Small safe events remain unchanged. Call metadata must still pass the original
  guard. Approval requests, assistant messages, artifacts and usage events are
  never silently altered to bypass that guard; they retain their existing
  payload limits. Downloadable representations for oversized semantic events
  remain future work.
- Authored write inputs must fit within 120 KiB and pass the existing sensitive
  data checks before requesting approval. The reserved space covers approval
  metadata and the binding hash. Inputs that cannot be presented in full become
  explicit tool errors before any approval, sandbox allocation or write effect.
  Canonical hashing and the approval service's exact-input checks are unchanged.
- Acceptance exercises large and sensitive task data through the actual private
  HTTP service and public agent API, including successive turns and stream replay.
  The private journal retains exact data while public stored events pass their
  existing safety/size checks. Engine tests verify exact large file writes and
  rejection of unreviewable programs before effects; core tests prevent protected
  event types or unsafe metadata from being made acceptable through projection.
- No provider or production service was used. The default EVE transport remains
  unchanged; these display projections belong to the opt-in native transport.


### Milestone 3b5ad

- The native engine advertises and executes `web_fetch` without allocating a
  sandbox. Input validation follows the pinned framework schema; runtime defaults
  are Markdown, 30 seconds and a maximum 120-second timeout. The original run
  deadline and cancellation also cover the operation.
- HTTPS destinations reject credentials, localhost and the source's private,
  reserved and transition-address ranges. All returned IPv4/IPv6 DNS answers are
  checked before being pinned to a credential-free request. The client disables
  proxies and redirects. Redirects return an explicit destination for a separate
  tool call; a Cloudflare challenge gets at most one retry with the source's
  alternate user agent and a fresh address check.
- Responses are limited to five MiB on the wire and after decompression, including
  gzip, deflate and Brotli. HTML can be returned as Markdown, text or unchanged
  HTML. Conversion uses a native HTML parser and the configured source renderer's
  rules, followed by its 50-KiB/2,000-line output budget and UTF-16 line cap.
- Additional native resource bounds reject more than 64 DNS answers, markup with
  over 50,000 opening brackets, DOMs above 100,000 nodes/256 levels and conversions
  above eight MiB. The DOM owns nodes in a flat arena for bounded destruction;
  comment/empty-node removal and hidden-content filtering avoid repeated scans.
  Plain-text/HTML retrieval remains available for pages too complex to convert.
- Request dispatch commits before network IO. Completed tool results are durable;
  interrupted reads can be repeated after an authoritative reload without
  repeating the completed model step. Errors produce ordinary tool results, and
  unsafe literal URLs never reach a transport or sandbox.
- Source fixtures cover 13 input cases, 50 addresses, 30 HTML conversions, six
  output limits, 11 low-level requests and six tool executions. They run against
  in-memory fetch/dispatch implementations, never the network. Local HTTP tests
  cover pinned connections, headers, decompression, oversized/chunked responses
  and redirect-body cancellation. Engine tests cover receipt failures and reads
  after worker replacement. Live HTTPS/provider qualification remains pending.
- This completes public page retrieval only. Provider web search, interactive
  questions, agent delegation, remaining background work, billing/calls,
  Rust UI/macOS and final migration/deployment qualification remain outstanding.

- Full milestone gate passed: 497 Rust tests, 2,959 enabled TypeScript tests,
  all source-fixture drift checks, formatting, Clippy and all three package
  typechecks. Evidence: `.forge/rust-rewrite/milestone-3b5ad-verified.log`.


### Milestone 3b5ae

- Session input/output usage now survives user turns, failures, cancellation and
  provider changes. Per-run usage events remain deltas for the application's
  accounting. Compaction continues to follow the source's separate summary-usage
  behavior; this does not implement pricing or billing.
- Exhaustion parks before the next model call. The existing Forge approval ledger
  presents the source continuation prompt and the exact limit/usage binding.
  Approval grants the captured input and output allowances above current session
  usage; denial emits cancellation without further model or tool work. Its
  terminal cancelled phase preserves that outcome on reconnect after the event
  cursor, and a later user turn still inherits the consumed session allowance.
- The private request uses a UUID and Forge's approve/deny response options. The
  source uses continue/stop IDs; the private adapter translates through the
  existing boolean decision contract. This internal request is never advertised
  as a model tool and grants no capability or sandbox permissions.
- Request, decision and grant checkpoints tolerate lost acknowledgements and
  replay. Repeating a recorded decision cannot grant twice; conflicting/stale
  decisions fail. Amounts offered before a deployment remain fixed across its
  restart. The original run deadline still applies during the approval pause.
- Explicit private migration 4 reconstructs usage for older snapshots along their
  owned conversation chain. Existing budget snapshots are independent anchors,
  retaining grants and tolerating previously retained-away ancestors. Missing
  legacy ancestry and out-of-range totals abort the upgrade. Changed snapshots
  advance revision and revoke their previous worker lease.
- Tests cover source arithmetic/prompt fixtures (42 cases and 30 requests), worker
  replacement, before/after persistence failures, denial, malformed state,
  ordinary approval-route integration and independent run/session accounting.
  Live providers, general questions, provider search, delegation, remaining
  background work, billing/calls, Rust UI/macOS and final qualification remain.

- Full milestone gate passed: 504 Rust tests, 2,959 enabled TypeScript tests,
  source-fixture drift checks, formatting, Clippy and all three package
  typechecks. Evidence: `.forge/rust-rewrite/milestone-3b5ae-verified.log`.


### Milestone 3b5af

- The model protocol layer accepts the pinned OpenAI Responses `web_search` and
  Anthropic `web_search_20250305` definitions. Requests, item references, search
  history, opaque Anthropic results and provider errors follow SDK fixtures.
  Chat-completions providers omit the unsupported provider tool as the SDK does.
- Stream parsing distinguishes provider-executed search from authored function
  calls. Search results require their matching completed call and a terminal
  response; duplicate, foreign, unsupported and incomplete items fail closed.
  Search-only results retain the provider's stop reason for the engine's later
  continuation decision. No host capability or sandbox executes these parts.
- URL citations retain source links and native display metadata, plus provider
  annotations needed by subsequent model steps. Anthropic encrypted citation
  references stay in the private provider history. Existing event and body byte
  bounds still apply; citation arrays additionally cap at 1,024 entries.
- Source fixtures capture 24 requests and 14 streams using the installed SDKs
  with in-memory fetches. Tests cover request/history parity, results, citations,
  truncated responses, forged provider actions and malformed/oversized metadata.
- This milestone does not yet advertise search in the engine. Execution receipts,
  conversation/compaction handling and public presentation follow in the next
  milestone. Inspection also found that EVE's dynamic model reference drops the
  source field used to select a search backend, defaulting it to the Gateway's
  parallel tool. Native enablement will use the authenticated provider binding;
  it does not change the existing default EVE transport.

- Full milestone gate passed: 508 Rust tests, 2,959 enabled TypeScript tests,
  all source-fixture drift checks, formatting, Clippy and three package
  typechecks. Evidence: `.forge/rust-rewrite/milestone-3b5af-verified2.log`.

### Milestone 3b5ag

- Native model steps advertise the supported search tool from the authenticated
  provider binding. OpenAI Responses and Anthropic use their native search
  dialects; chat-completions models do not receive an unsupported definition.
  The default EVE transport is unchanged.
- Provider searches are part of the model's atomic completion receipt. Their
  calls and results never dispatch host capabilities or create a sandbox.
  A completed search after the last nonblank assistant text starts another model
  step, matching five continuation-order fixtures from the installed harness.
  Completed receipts survive worker replacement without repeating the search;
  an uncommitted model response may be retried.
- Search results and annotations retain the opaque data required by later model
  steps in the same run. New user turns convert searches to ordinary call/result
  history, remove provider references and encrypted content, and retain readable
  citation links. Calls remain grouped before their materialized results, so
  mixed host/search exchanges keep valid message ordering.
- Public search receipts omit encrypted content. Native assistant events expose
  at most 32 distinct HTTP(S) citation links, bounded title/URL lengths and an
  omitted count within the existing payload limit. Credentials, unsafe schemes
  and sensitive metadata are excluded; original assistant content must still
  pass the full semantic payload guard. The reference transcript does not render
  this metadata; citation rendering belongs to the Rust UI milestone.
- Tests cover all 14 provider stream fixtures through the engine, continuation
  order, interrupted commits, forged actions, private/public HTTP delivery and
  PostgreSQL-backed history across both native providers and chat-completions.
  Live model/search providers, general questions, delegation, remaining services,
  Rust UI/macOS and final qualification remain outstanding.

- Full milestone gate passed: 516 Rust tests, 2,959 enabled TypeScript tests,
  all source-fixture drift checks, formatting, Clippy and three package
  typechecks. Evidence: `.forge/rust-rewrite/milestone-3b5ag-verified.log`.

### Milestone 3b6

- `cargo run -p forge-server --bin forge-retention -- agent` runs the existing
  artifact, attachment and upload cleanup services together, with the source
  limit of 1,000 candidates per sweep. Every started sweep settles before the
  process returns, including when another sweep fails early.
- The job records `agent.retention` health using the existing operational table.
  Success advances `completed_at`; partial object failures and query failures
  advance only `failed_at`. Reports contain counts, and process errors contain
  fixed codes without SQL, credentials, storage paths or private file content.
  Any cleanup failure produces an unsuccessful process exit.
- Native operator commands require an explicit `DATABASE_URL` and
  `FORGE_ENVIRONMENT`, reject production-to-development downgrades and never load
  dotenv files. The existing jobs operator shares the same validation. Storage
  and recovery-journal configuration are checked before the retention database
  connection is opened. No external schedule is registered by this command.
- Acceptance runs the real executable with local files and a separate disposable
  database containing all 76 application migrations. It covers partial deletion
  failures, retries, successful/failure heartbeat transitions, a failed query
  alongside another completing sweep, upload-token quarantine and redacted CLI
  failures. Existing service tests retain their journal and concurrency coverage.
- This job cleans application file objects only. Product/desktop retention,
  private native-runtime/sandbox retention, other scheduled services and final
  deployment qualification remain separate unfinished work.

- Full milestone gate passed: 519 Rust tests, 2,959 enabled TypeScript tests,
  source-fixture drift checks, formatting, Clippy and three package typechecks.
  Evidence: `.forge/rust-rewrite/milestone-3b6-verified.log`.

### Milestone 3b7

- `cargo run -p forge-server --bin forge-retention -- product` composes the
  existing issue purge (25 candidates), durable workflow retention, permanently
  deleted teams and optional desktop-draft cleanup. The command shares the
  explicit environment validation and redacted operational reporting of agent
  retention. Cleanup failures never advance successful `product.retention`
  freshness; no schedule or production setting is changed by this command.
- Team deletion and draft expiration use the source's strict 30-day cutoff.
  Recovery cleanup is enabled only with the journal flag and removes at most
  1,000 operations published strictly more than 365 days earlier, deleting their
  events in the same transaction. Unpublished operations and exact-boundary
  records remain. Recovery bookkeeping does not recursively journal itself.
- Desktop cleanup is gated by `FORGE_DESKTOP_RELEASE_ENABLED`. Eligible drafts
  enter a committed `expiring` state before object deletion; prior expiring
  releases are retried regardless of creation age. Published, paused and
  superseded releases do not become eligible through age alone.
- Each expiring release and its artifact rows are locked while its artifact
  objects, manifest and both architecture checksum files are deleted. The parent
  lock also fences late artifact insertion through its foreign key. Any object
  deletion error retains the database records needed for a retry. Product row
  mutations use the existing recovery-aware transaction adapter.
- The native R2 adapter uses explicit credentials and bucket, validates endpoint
  configuration, limits deletion requests to the provider's 1,000-key/1,024-byte
  key bounds, checks per-object errors and bounds provider work to 30 seconds.
  Tests use a local HTTP endpoint; live R2 qualification remains pending.
- Acceptance uses another isolated disposable database for the global product
  job, with strict cutoff cases, disabled cleanup gates, published/unpublished
  receipt retention, failed desktop cleanup, retry, concurrent artifact insertion
  and the actual product command. Other background services, private runtime
  cleanup, Rust UI/macOS and final qualification remain unfinished.

- Full milestone gate passed: 522 Rust tests, 2,959 enabled TypeScript tests,
  all source-fixture drift checks, formatting, Clippy and three package
  typechecks. Evidence: `.forge/rust-rewrite/milestone-3b7-initial.log`.

### Milestone 3b8a

- Invitation policy now matches the application's pending/expired status rules,
  exact 15-minute reminder boundary, workflow start eligibility and explicit
  workspace allowlist. A source exporter evaluates the owning TypeScript modules
  with an in-memory provider: 84 delivery cases, 24 start states, 90 feature gates,
  44 provider errors and 24 rendered initial/reminder messages. The full gate
  checks drift and compares native policy, text, tags and HTML hashes.
- The native mail adapter supports separate stable initial/reminder effect keys,
  provider delivery IDs, retryable error classification and the source's five-
  second/one-minute retry delays. Responses are limited to 64 KiB and work to
  15 seconds; redirects and ambient proxies are disabled. Errors retain only
  status/retryability, with no provider body, recipient or exception text.
- Local HTTP acceptance covers stable keys, receipt validation, provider errors,
  malformed/oversized responses, redirects, unavailable providers and staging
  restrictions. Provider configuration permits HTTPS or explicit loopback HTTP
  fixtures; environment configuration selects the fixed Resend HTTPS endpoint.
- The first full gate exposed fixed preview padding inherited from the original
  static template export. Preview text now follows React Email's 150-UTF-16-unit
  truncation and dynamic whitespace padding. Expanded parity fixtures include
  long names, emoji crossing the truncation boundary and HTML/marker text.
- [Resend's delivery keys expire after 24 hours](https://resend.com/docs/dashboard/emails/idempotency-keys).
  The durable workflow must persist a conservative first-dispatch deadline and
  require reconciliation for unknown outcomes after that window. This checkpoint
  implements the transport/policy boundary only; lifecycle persistence, live
  permission checks, reminder scheduling and HTTP enablement follow in 3b8b.
  No real email was sent and the workflow-enabled endpoint remains unavailable.

- Full milestone gate passed: 528 Rust tests, 2,959 enabled TypeScript tests,
  source-fixture drift checks, formatting, Clippy and three package typechecks.
  Evidence: `.forge/rust-rewrite/milestone-3b8a-verified.log`.

### Milestone 3b8b

- Workflow-enabled invitation requests now reserve an existing-schema business
  workflow and its native background job in one recovery-aware transaction.
  The deployment flag plus workspace allowlist still gates new invitations.
  `/api/workspace/invitations/retry` requires a live owner/admin session and
  scopes the run to that workspace. Existing SDK-owned runs are never adopted.
  A repeated invitation/resend keeps the source's original business/effect
  identity; it does not create another initial email.
- `cargo run -p forge-server --bin forge-invitations -- run [job-id]` runs one due
  lifecycle job using explicitly configured database, mailer and application URL.
  It never reads dotenv files or installs a schedule. Between initial delivery,
  the 24-hour reminder and the originally captured invitation expiry, the job
  releases its lease and records its next eligible time in PostgreSQL.
- The worker resolves the inviter from the persisted invitation and rechecks
  current membership and workspace policy before reserving delivery and again
  before provider I/O. Invitation, inviter membership/user and workspace locks
  cover the bounded send. Canceled, accepted, expired and near-expiry invitations
  follow the source policy; extending expiry never causes an early expiration.
- Dispatch is committed before provider I/O. The delivery ID, completed external
  step and lifecycle receipt then commit together under the current lease. An
  interrupted attempt reuses the source effect key and exact payload digest.
  Only the digest and small lifecycle metadata enter job checkpoints; mail body
  and recipient details are not copied into the job ledger or CLI output.
- A persisted 23-hour-55-minute replay deadline leaves margin below Resend's
  24-hour key lifetime. Unknown outcomes past that deadline, or payload changes
  during an uncertain retry, require operator reconciliation. The existing
  `forge-jobs resolve`/`replay` flow can confirm delivery without sending again.
  Temporary mail failures use source retry delays; native jobs allow at most 20
  failed claims before operator recovery. Normal lifecycle deferrals do not
  consume that retry allowance. Terminal native jobs mark their business run
  failed; external SDK ownership remains untouched.
- Acceptance covers concurrent reservation/claim, the full initial/reminder/
  expiry sequence, cancellation and revoked authority, retry delays, provider
  acceptance followed by worker loss, expired/changed uncertain retries, manual
  reconciliation, journal preparation and lost archive acknowledgements. A local
  provider test joins the PostgreSQL worker to the actual native mail adapter.
  HTTP and real operator-binary tests cover queueing, isolation and configuration.
  No real emails or production mutations are performed. Workflow health checks,
  scheduled deployment, live-provider qualification and other remaining services
  still need their own milestones.

- Full milestone gate passed: 539 Rust tests, 2,959 enabled TypeScript tests,
  source-fixture drift checks, formatting, Clippy and three package typechecks.
  Evidence: `.forge/rust-rewrite/milestone-3b8b-initial.log`.

### Milestone 3b8c

- `cargo run -p forge-server --bin forge-health -- workflows` checks the existing
  business-workflow ledger without delivering mail, reclaiming leases or changing
  workflow state. It requires an explicit database/environment and does not load
  dotenv files, provider credentials or external schedules.
- A source exporter evaluates the owning health script against an isolated
  relational adapter, with 136 cases for missing SDK owners, terminal failures,
  initial delivery delay and overdue reminders. Native policy retains the exact
  inclusive five-minute, fifteen-minute and 24-hour-15-minute thresholds and the
  source's initial-effect precedence.
- Native jobs are additionally checked for missing/mismatched ownership, terminal
  job failure, expired leases, completed-job/state inconsistencies and wakes that
  are overdue by five minutes. A legitimate future reminder/expiry wake remains
  healthy. SDK-owned work is assessed with the original rules.
- Collection uses one read-only, repeatable-read snapshot, pages of 1,000 runs,
  indexed native-job lookup and a 60-second collection deadline. Reports count
  all failures but expose at most 1,000 issue records plus an omitted count.
  Records contain only workflow/job identifiers, state and fixed issue codes;
  they do not expose job inputs, provider IDs, SDK IDs or private mail content.
- Workflow and retention jobs share operational heartbeat storage. Only a clean
  health result advances `completed_at`; unhealthy results and query failures
  advance `failed_at` while preserving the last success. Unexpected CLI errors
  expose one fixed code. Global acceptance uses a seventh disposable database so
  deliberately failed jobs in other suites cannot contaminate its results.
- Acceptance covers the source fixtures through PostgreSQL, native stalls and
  future schedules, more than 1,000 failures, redacted real-command output,
  successful/failure freshness and a failed query. Deployment scheduling, live
  provider qualification, the remaining services, Rust UI/macOS and final
  migration qualification remain separate unfinished work.

- Full milestone gate passed: 543 Rust tests, 2,959 enabled TypeScript tests,
  source-fixture drift checks, formatting, Clippy and three package typechecks.
  Evidence: `.forge/rust-rewrite/milestone-3b8c-initial.log`.

### Milestone 3b8d

- The full reference-test stage now owns three temporary PostgreSQL clusters for
  the source suites that explicitly support local acceptance: durable jobs
  (`127.0.0.1:56464/for64_jobs_test`), SLA deadlines
  (`127.0.0.1:56525/for125_sla_test`) and preference import
  (`127.0.0.1:55444/for144_acceptance`). Occupied ports fail instead of reusing an
  existing database. Every cluster is stopped and removed after the run.
- Jobs and SLA receive all reference migrations in journal order. Preference
  import applies that same journal through its own migration checkpoints. The
  original assertions and database-target guards remain unchanged, including
  the job/SLA tests that kill independent workers around real commit boundaries.
- A minimal child environment contains only local runtime settings and the three
  generated fixture URLs. A temporary Bun launcher disables automatic dotenv
  loading for the main run and the spawned workers. Other external fixture
  opt-ins are not inherited from the invoking shell.
- This replaces the ordinary reference-test command inside `rewrite:verify`;
  every original workspace test suite still runs once at the milestone boundary.
  Cloud-specific fixture suites, browser/desktop and live-provider qualification
  remain separately pending.

- The initial gate found a fixture-role mismatch: the jobs audit requires its
  original local role `for64`. The runner now provisions that role rather than
  changing the audit assertion. No application source or assertions were changed.
- The complete rerun passed: 543 Rust tests, 3,013 TypeScript tests (54 previously
  skipped local PostgreSQL tests included), source-fixture drift checks,
  formatting, Clippy and three package typechecks. 607 reference tests across
  31 files still require external fixtures and remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b8d-verified.log`.

### Milestone 3b9a

- Rust now validates and persists workspace/team templates, selects eligible
  member/non-member defaults and preserves recurring-issue authoring definitions
  in the existing tables. Template application into canonical issues/projects
  remains a separate pending service; this milestone does not claim that path.
- The source exporter records 216 validation/normalization cases, six empty
  templates, 15 timezone-sensitive recurring defaults and the exact eight-million
  serialized UTF-16-unit payload boundary. Legacy template documents retain their
  own editor vocabulary, attachment rules and unknown node metadata.
- Mutations recheck live session authority, accessible teams and workspace member
  references under the workspace/definition locks. Duplicate names serialize by
  scope and kind. Template kinds remain immutable, defaults exclude ineligible
  forms, and recurring updates/deletions require the reviewed revision.
  Rust additionally makes every saved revision advance by at least one millisecond
  to prevent same-millisecond writes from bypassing stale-edit protection.
- Template HTTP routes require the existing session/workspace binding and support
  up to 32 MiB of transport bytes. Bounded JSON parsing covers both HTTP and stored
  documents so the valid 64-node depth remains readable. The source's disabled
  recurring-issue feature ceiling remains enforced at every public recurring
  route; internal storage qualification does not activate that product feature.
- Team-directory loading can share its caller's transaction, avoiding a second
  pool checkout and keeping template authority/read data in the same transaction.
  Recovery preparation precedes mutations, including cascading default clearing.
- Acceptance covers concurrent duplicate creation and stale saves, future legacy
  revisions, private visibility, foreign members/workspaces, role revocation,
  default eligibility, recurring revisions, journal failure and large/deep HTTP
  round trips. Initial gates caught an unnecessary borrow and an incorrect new
  recovery-test expectation: migration 0049 journals the template deletion and
  its existing foreign key clears the default during replay. Both were corrected.
- The milestone runner now supplies `VITEST_MAX_WORKERS=2` through Turbo's
  environment allowlist. Earlier reference runs hit UI timeouts under the default
  CPU-wide concurrency; the bounded run passed with original assertions and
  timeout limits unchanged. Ordinary developer commands keep their defaults.
- Full verification passed: 550 Rust tests, 3,013 enabled reference tests,
  source-fixture drift checks, formatting, Clippy and all three package
  typechecks. The 607 external-fixture tests across 31 files remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b9a-bounded.log`.

### Milestone 3b9b

- The template application directory combines accessible workspace/team
  definitions, preserves member/non-member preselection and binds each choice to
  the source-compatible payload/timestamp hash. Reference selectors return only
  visible projects and enabled workspace initiatives. Application remains behind
  `FORGE_FEATURE_TEMPLATES=true`; authoring does not activate it.
- A single `templates.apply@1` command composes the existing canonical issue,
  project and initiative handlers. Issue trees, form answers, project milestones,
  dependency edits and initiative membership share one receipt, audit, outbox and
  recovery-prepared transaction. No nested command independently commits.
- Current session authority, template visibility and created resource visibility
  are rechecked on replay. Changes to a template do not repeat an already committed
  creation. Missing templates and revoked result visibility keep the original
  command identity. Only pre-commit validation failures are repairable; recovery,
  SQL transport and deferred COMMIT failures remain errors.
- The source exporter records 47 input contracts, 175 form cases, 19 legacy
  description conversions and three revision hashes. PostgreSQL/HTTP acceptance
  covers exact concurrent retries, distinct creations, forms, scope/defaults,
  private dependencies, atomic nested creation, rollback, replay revocation,
  deleted templates, preparation failure and a real deferred COMMIT failure.
- Initial verification caught a complex tuple in a test and a rollback fixture
  that attempted to save an already-invalid status. The test now removes a status
  after saving a valid template, retaining the database definition constraint.
  A subsequent run exposed macOS returning no native TLS roots during storage SDK
  construction. The disposable Rust runner now copies and checks the system PEM
  bundle on macOS and supplies it through `SSL_CERT_FILE` for its child tests.
  Production TLS configuration and certificate verification are unchanged.
- Full verification passed: 560 Rust tests, 3,013 enabled reference tests,
  all source-fixture drift checks, formatting, Clippy and three package
  typechecks. The 607 external-fixture tests across 31 files remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b9b-trust-bundle.log`.

### Milestone 3b10a

- Shared-loop contracts now preserve strict command boundaries, revision and
  approval identities, supported entity/property combinations, nested condition
  depth and total-leaf limits, comment modes, schedule inputs and normalized
  published fields. This milestone does not activate loop routes or workers.
- Event matching retains empty-value sentinels, literal case-insensitive text,
  actual collection additions/removals, ordered property changes, linked member
  mentions, new comment threads and triage-entry behavior with post-change
  conditions. Numeric and boolean snapshots retain JavaScript string semantics.
- Calendar scheduling coalesces missed ticks, preserves the original interval
  anchor, applies selected weekdays only in active weeks, clamps short months
  and leap years, advances missing wall times and chooses repeated wall times
  once. Hourly intervals remain elapsed-time intervals. Source timezone aliases and
  numeric UTC offsets remain supported. Published starts require seconds; the
  calendar function also preserves the source's direct minute-precision inputs.
- Published model selection uses the existing Auto route with cloud/native
  candidates only, validates explicit reasoning through the manual-effort
  contract, and retains Auto's selection and audit fields. Scheduler-driver and
  feature-gate policy preserve the source defaults; execution/cancellation/lease
  constants are available for the following storage/runtime integration.
- The deterministic source exporter adds 1,924 contract cases, 708 condition
  cases, 723 events, 576 schedules, 105 local-date conversions, 35 model routes,
  six scheduler choices and 45 trigger labels. Its output is included in every
  milestone's source-drift gate.
- Initial verification exposed the source's stricter timestamp/local-date
  boundary and chrono-tz's fixed offsets beyond its precomputed transitions.
  Loop scheduling now uses pinned Jiff with bundled TZif data and recurring
  transition rules; it never depends on host timezone files. Calendar-year
  rollover also preserves the source's signed six-digit ISO years. The
  comparison tests report all mismatches in each affected category together.
  The first run's rustdoc phase also saw the new dependency before rebuilding
  the crate; the complete rerun verifies one consistent code/dependency state.
- The next run isolated the remaining failures to Intl's `CST` alias and the
  test reader's RFC3339 parser rejecting the expected signed six-digit year.
  The fixture now records the source epoch timestamp for display comparisons,
  while still comparing the complete ISO output. A shared timezone adapter maps
  the 28 accepted ICU legacy identifiers to their canonical zone rules. Cycles
  and recurring-template defaults use this adapter too, with 99 source calendar
  cases for each path, avoiding the same accepted-name/runtime mismatch there.
- Full verification passed: 568 Rust tests, 3,013 enabled reference tests,
  all source-fixture drift checks, formatting, Clippy and three package
  typechecks. The 607 external-fixture tests across 31 files remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b10a-aliases.log`.

### Milestone 3b10b

- Loop source normalization and activity binding are now ported from the owning
  service, with 1,295 snapshot cases, 225 current-activity checks and 357 native
  change/event cases. Current comment text and linked mention sets must match;
  edits, deletions and duplicate activity identities cannot expose stale content.
- Versioned definition commands, immutable published revisions, manual run
  captures, approval requests and cancellation use the existing canonical
  command transaction. Concurrent retries share one receipt/audit/outbox effect;
  role, session, team and workspace policies are checked again before replay.
  Saved run fields retain the revision that authorized the event.
- Team directories include bounded definitions, revisions, selectors and run
  histories. History intersects captured/current team access and checks live
  sources, hiding result/thread/approvals when a source becomes unavailable.
- Webhook secret rotation is deterministic for a command identity; receipts
  contain no secret. Incoming requests require the current hash and live external
  source policy, cap transport at 128 KiB, reject non-finite JSON, preserve source
  UTF-8/BOM and JavaScript-number behavior, and key retries by secret generation
  plus caller event identity. Recovery preparation precedes run capture.
- HTTP management retains session/workspace binding and same-origin protection;
  the bearer-authenticated webhook route has its separate request contract.
  These routes queue work only: native dispatch, current loop principals and
  coordinator execution remain the following milestone, and readiness remains
  unqualified.
- Initial verification found an activity-helper ownership error before Rust
  tests could compile. All 3,013 reference tests and three typechecks passed in
  that run. After fixing ownership, the build check identified a webhook handler
  borrowing the request body across an await; headers/body now have independent
  ownership. All-target Clippy passed after both corrections. Full verification
  is pending. Initial evidence: `.forge/rust-rewrite/milestone-3b10b-initial.log`.
- The build-fixed full run passed the HTTP acceptance and seven of eight loop
  database scenarios, and exposed three remaining failures: generic contract
  errors changed the source activity message; future-start validation incorrectly
  used recurrence calculation with an unsupported ancient timestamp; and the
  recovery fixture updated workspace policy without preparing its journal.
  Activity errors now retain their exact message, published starts use the
  existing timestamp parser directly, and fixture policy changes use a prepared
  transaction. The schedule regression uses a fixed clock and checks both daily
  and weekly anchors. All reference tests and typechecks passed in that run.
  Evidence: `.forge/rust-rewrite/milestone-3b10b-build-fixed.log`.
- Full verification passed: 581 Rust tests, 3,013 enabled reference tests,
  all source-fixture drift checks, formatting, Clippy and three package
  typechecks. The 607 external-fixture tests across 31 files remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b10b-corrections.log`.

### Milestone 3b10c

- Native event scans claim pending audience rows with `SKIP LOCKED`, retain a
  shared definition lock through capture, and match the current published rule.
  The source-change identity excludes the audience team, so projects spanning
  several teams capture one immutable run per matching Loop. Unmatched and
  unavailable-source events are acknowledged without launching an agent.
- Schedule scans retain the due occurrence identity and coalesce missed ticks
  into one queued run before advancing beyond the scan clock. Cycle boundaries
  use the saved cycle timezone and the day after the inclusive end date; events
  before enablement are not backfilled. Concurrent scans skip locked definitions.
- Approval expiry uses the original start deadline and preserves cancellation
  requests. Expired worker leases become uncertain, retaining their result and
  decision; they never return to the runnable queue. Every capture, event
  acknowledgement, schedule advance and expiry prepares the recovery journal.
- Acceptance covers real migration event producers, final project memberships,
  concurrent audience deduplication, private/archived sources, enablement timing,
  activity edits and metadata, rollback, disable/capture lock ordering, missed
  schedules, DST cycle boundaries, expiry and preparation failure before effects.
- This milestone provides internal queue/maintenance APIs. Live loop principals,
  coordinator execution and scheduler HTTP activation remain subsequent work.
- The initial gate passed six of seven new dispatch scenarios, including the
  concurrent disable/capture race. The cycle scanner decoded text columns as SQL
  dates; it now retains their stored strings and parses the completion boundary
  explicitly. The recovery test reached its final assertion after all injected
  failures and retries passed, but incorrectly expected ordinary inserts in the
  deletion journal. It now verifies preparation/publication acknowledgements,
  persisted operation receipts and final queue state, matching migration 0049.
  All 3,013 enabled reference tests and three typechecks passed in that run.
  Evidence: `.forge/rust-rewrite/milestone-3b10c-initial.log`.
- The corrections gate passed all **589 Rust tests**, **3,013 enabled reference
  tests**, and **three typechecks**, plus fixtures, formatting and Clippy. The
  607 external-fixture tests in 31 files remain skipped, not counted as passes.
  Evidence: `.forge/rust-rewrite/milestone-3b10c-corrections.log`.

### Milestone 3b10d

- Resource predicates receive the live actor explicitly throughout issues,
  projects, documents, planning, histories, relationships, imports, templates,
  files and loop contexts. Loop scopes permit their own team, plus public teams
  only when the resolved scope permits them. Human membership in another team
  and a supplied administrative role cannot expand a loop's resource scope.
- Workspace-only projects and workspace/shared documents require broader loop
  scope. Every resource predicate also checks current membership or an enabled,
  nondeleted loop with a running/waiting run, including resources with no team.
  UUID parsing precedes SQL formatting; malformed scope fails closed while
  preserving parameter types. Team locks and archived-team reads use the same
  predicates, as do label usage counts and project team projections.
- Six database scenarios cover private own-team access without membership,
  narrower issue-only credentials, membership/role escalation attempts, scoped
  project/document sources, shared documents, inactive resources, disabled or
  terminal loops, cross-workspace and malformed identities, ordinary membership
  revocation, archived team visibility and shared directory/count projections.
- This completes the resource-policy prerequisite. Live loop authority,
  artifact publication and bound coordinator execution remain gated; ordinary
  command authority still rejects loop principals.
- The initial gate passed all prior Rust tests and five new scope scenarios
  (594 passes total), plus all 3,013 enabled reference tests and three typechecks.
  The remaining new scenario stopped at a fixture foreign-key violation: adding
  a synthetic principal to another team requires a workspace membership first.
  The fixture now supplies that membership after proving private own-team access
  without one. Its role/team escalation denials remain unchanged. Broad-scope
  and ordinary-role fixtures also reflect the corresponding live team/role state.
  Evidence: `.forge/rust-rewrite/milestone-3b10d-initial.log`.
- The corrected gate passed all **595 Rust tests**, **3,013 enabled reference
  tests**, and **three typechecks**, including fixture checks, formatting and
  Clippy. The 607 external-fixture tests in 31 files remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b10d-fixtures.log`.

### Milestone 3b10e

- Loop principals and linked agent callbacks revalidate the captured run, current
  definition, team, source, external-source policy and original four-minute
  deadline inside the consuming transaction. Scope is rebuilt from captured and
  current access, with a member role and no model-connection write grant. Only an
  internal loop principal with an actual pending cancellation can use the narrow
  cancellation exception; callbacks cannot inherit it. Ordinary agent callbacks
  keep their existing membership path.
- Commands set the transaction-local loop-run marker before authorization and
  receipt handling, preventing recursive native event production. Approvals,
  capabilities and artifact access bind loop principals to their exact captured
  agent run, including different occurrences sharing the same synthetic user.
- Model catalogs, routing refresh and runtime credentials restrict loops to
  workspace connections with server-capable native execution. Personal and local
  credentials remain unavailable even if owned by the synthetic principal.
- Loop uploads commit an exact durable reservation before provider I/O, then
  revalidate authority and the reservation lease before publishing metadata and
  its event atomically. Source issue locks precede principal locks. Interrupted
  futures leave reservations for bounded cleanup; failed byte deletion retains
  them. Recovery probes preserve published bytes and never hide a known failure
  to publish the independent recovery journal.
- Ten new acceptance scenarios cover live identity and source revocation, narrow
  and captured scopes, original deadlines, cancellation, exact approval/artifact
  binding, command replay and recursion suppression, model restrictions, upload
  interruption/expiry/compensation, and independent recovery failure. All use
  disposable local PostgreSQL and local provider/blob doubles. The full gate is
  pending; coordinator execution and scheduler wiring remain a later milestone.
- The initial gate stopped Rust compilation at one approval lookup still calling
  the replaced synchronous run-binding helper. The lookup now checks the same
  transaction-bound run identity before searching direct or program approvals.
  All 3,013 enabled reference tests and all three typechecks passed. Rust
  acceptance remains unverified until the corrected full gate completes.
  Evidence: `.forge/rust-rewrite/milestone-3b10e-initial.log`.
- The next gate passed 604 Rust tests, all 3,013 enabled reference tests and all
  three typechecks. Nine of ten new scenarios passed. The remaining model fixture
  tried to update an immutable owner; it now inserts the intended personal owner
  at creation, with a correctly bound encrypted credential and catalog. Its
  personal/local/external access denials are retained, with an additional native
  catalog-entry check. Shared test helpers are declared once per test binary to
  satisfy Clippy's duplicate-module rule. Database constraints remain unchanged.
  Evidence: `.forge/rust-rewrite/milestone-3b10e-binding-fixed.log`.
- The corrected full gate passed **605 Rust tests**, **3,013 enabled reference
  tests**, and **three typechecks**, including all fixtures, formatting and
  Clippy. The 607 external-fixture tests in 31 files remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b10e-fixtures.log`.

### Milestone 3b10f

- The worker claims queued work, pending approval decisions and cancellations with
  row locks plus a workspace advisory lock. A second check enforces one active
  run per workspace. Uncertain starts quarantine that workspace for the existing
  lease window and are never automatically requeued. Recovery acknowledgement
  must succeed before the executor is contacted.
- A private coordinator binding permits only the captured loop, thread and agent
  run. Ordinary personal-thread access remains fenced. The cloud executor uses
  workspace server models, immutable captured instructions, current source
  context, explicit reasoning only when selected, and the original four-minute
  deadline. The per-user budget is removed for synthetic principals while the
  workspace budget remains enforced. Local execution remains unavailable to loops.
- Approval decisions recheck live membership, team visibility and invocation
  policy. The coordinator repeats this check in the resolution transaction and
  attributes the approval to its human reviewer there. Lost reviewer access
  returns the loop to waiting. Concurrent cancellation survives both waiting
  results and execution failure; disabled loops can settle their cancellation
  without extending the original execution window.
- Cloud execution refuses to dispatch an already-created reserved agent run,
  persists bounded progress, and requires a terminal or waiting agent state.
  Settlement updates only a still-running loop; ambiguous execution becomes
  uncertain rather than retrying effects.
- Ten new database/recovery scenarios exercise workspace contention, concurrent
  cancellation, uncertainty quarantine, source and deadline revocation, reviewer
  revocation, reserved identity and shared-thread boundaries, real coordinator
  approval resumption and cancellation, workspace budgets, and failed claim
  acknowledgement. Provider calls use local runtime/model doubles. Scheduler
  HTTP/operator wiring remains the next integration step.
- The full gate passed **615 Rust tests**, **3,013 enabled reference tests**, and
  **three typechecks**, including all fixtures, formatting and Clippy. The 607
  external-fixture tests in 31 files remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b10f-initial.log`.

### Milestone 3b10g

- A dispatcher reconciles expired approvals and abandoned leases, captures native
  and calendar events, and awaits a bounded number of durable executions. An
  enqueue-only tick still reconciles expiry. The setup allowance is checked
  before every claim and does not reset an execution's original deadline.
- GET/POST `/api/internal/loops` authenticates the configured cron secret before
  accessing the database. It accepts the reference credential forms, rejects
  duplicate headers, and returns a no-store receipt after at most one settled
  execution. Disabled ticks return zero counters without a database. Failures
  return a bounded code without provider or credential details.
- `cargo run -p forge-server --bin forge-loops -- run [--watch]` uses explicit
  process configuration and the same recovery journal, storage and agent
  composition as the HTTP host. Watch mode waits five seconds after idle ticks;
  interrupt/termination stops new claims after the active dispatch settles.
  The existing scheduler driver can call the same HTTP contract. No scheduler
  registration, deployment or production configuration is changed.
- Seven new scenarios cover authentication, awaited settlement, disabled and
  unavailable workers, queue/expiry integration, setup limits between claims,
  native/calendar capture, and operator execution/idle shutdown. Global HTTP and
  operator scans use their own disposable PostgreSQL database. Full gate pending.
- The initial gate passed 621 Rust tests, all 3,013 enabled reference tests and
  three typechecks. One new calendar fixture incorrectly attempted to create a
  schedule in the past, which the existing policy rejected. The fixture now
  creates a future schedule and passes a later dispatch instant, preserving its
  capture and execution assertions. Formatting and Clippy also passed; the
  corrected full gate remains pending.
  Evidence: `.forge/rust-rewrite/milestone-3b10g-initial.log`.
- The second gate again passed 621 Rust tests, all reference tests and typechecks.
  The combined fixture then reached a mistaken event-count assertion: migration
  0068 emits nothing before an applicable loop is enabled. The fixture now
  explicitly checks that empty initial queue, then expects the one newly created
  source event. It retains the separate scheduled occurrence, one execution per
  tick and no-duplicate assertions. The ineffective fixture timestamp updates
  were removed. Application behavior and producer rules are unchanged.
  Evidence: `.forge/rust-rewrite/milestone-3b10g-calendar.log`.
- The corrected full gate passed **622 Rust tests**, **3,013 enabled reference
  tests**, and **three typechecks**, including all fixtures, formatting and
  Clippy. The 607 external-fixture tests in 31 files remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b10g-producer.log`.

### Milestone 3b11a

- Call inputs and VTT/SRT/speaker-labelled transcript parsing are ported against
  178 source contract cases, 108 transcript examples and 20 provider-selection
  cases. ECMAScript whitespace and UTF-16 regular-expression matching preserve
  Unicode speaker boundaries, while schema string lengths follow the installed
  Zod implementation. Explicit consent remains required for imports/connections.
- Calls use the existing schema, current actor and team visibility. Directories
  bound their results to the latest 100 calls and omit transcript contents;
  detail reads include them. Connection projections contain availability and
  ownership metadata without credentials or OAuth state. Loop principals retain
  their team scope and cannot acquire administrative retention privileges.
- Manual imports preserve speakers, timestamps, unique participants and duration,
  and enforce current retention plus the reference one-day future allowance.
  Notes retain their author, action changes bind both call and action, and
  administrators can disconnect a connection only in their own workspace.
- Retention setting changes and transcript redaction share one prepared recovery
  transaction. Expiry clears transcripts and summary leases while preserving
  summaries, decisions, notes and action items. Workspace locking serializes
  imports with retention changes and account/workspace lifecycle operations.
- Session-bound HTTP adapters expose directory/detail/import/note/action/
  retention/disconnect operations. Nine new reference, database, HTTP and recovery
  scenarios cover normalization, privacy, live authority, expiry boundaries,
  concurrent retention/imports, bounded directories and failed journal publication.
  OAuth exchange, provider synchronization and generated summaries remain
  subsequent milestones.
- The initial full gate passed 630 Rust tests, all 3,013 enabled reference tests,
  formatting, Clippy and three typechecks. One new fixture incorrectly expected
  a cross-workspace lookup after its helper had already switched the session's
  active workspace; current authority correctly returned `Forbidden` first.
  The fixture now asserts that stale-session rejection and independently checks
  `NotFound` using a current session from another workspace. Product behavior is
  unchanged. Evidence: `.forge/rust-rewrite/milestone-3b11a-initial.log`.
- The corrected full gate passed **631 Rust tests**, **3,013 enabled reference
  tests**, and **three typechecks**, including source fixtures, formatting and
  Clippy. The 607 external-fixture tests in 31 files remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b11a-authority.log`.

### Milestone 3b11b

- Meeting authorization and token requests preserve Google's and Teams' PKCE,
  Zoom's Basic authentication, exact callback/state fields, provider selection,
  token expiry and refresh-token carryover. Provider HTTP posts only to the fixed
  token endpoints, rejects redirects, bounds response size and has a 20-second
  timeout. Provider errors and credential values never enter callback redirects.
- The owning staging/preview isolation checks and reviewed resource manifest are
  ported into shared Rust policy and applied before provider requests. The source
  exporter captures six authorizations, 36 token exchanges, nine configurations
  and 328 deployment-isolation cases without contacting a provider.
- Connection starts require explicit consent, current administrator authority and
  current team access. Random state and PKCE values have 32 bytes of entropy;
  only the state hash is persisted. Requests expire after ten minutes and must
  be durably consumed before any token exchange. Tokens use the existing vault
  envelope bound to the exact workspace and meeting connection.
- Callback publication rechecks the current session, role and team. A consumed
  request retains its hash solely as a publication fence while its expiry and
  verifier are cleared; successful publication clears the hash too. This closes
  the reference implementation's late-publication race without changing the
  existing schema. A newer attempt, changed team or disconnected connection
  cannot be overwritten by an older callback.
- Startup composes injectable meeting settings. Bound POST connection starts and
  GET OAuth callbacks return the existing connected/error redirect with no-store
  and no-referrer headers. Eight new source, transport, database, HTTP and
  journal scenarios cover replay, expiry boundaries, concurrent callbacks,
  credential context, revoked access and independent journal failures.
  Native provider transcript synchronization and generated summaries remain
  subsequent work.
- The initial full gate passed 638 Rust tests, all 3,013 enabled reference tests,
  formatting, Clippy and three typechecks. The new recovery fixture incorrectly
  expected no connection events: migration 0049 records credential changes as
  null-valued redactions. The fixture now checks the exact four ordered patches,
  their patch action and the absence of private values. The replay protection,
  acknowledged-claim and committed-credential assertions remain unchanged.
  Evidence: `.forge/rust-rewrite/milestone-3b11b-initial.log`.
- The corrected full gate passed **639 Rust tests**, **3,013 enabled reference
  tests**, and **three typechecks**, including source fixtures, formatting and
  Clippy. The 607 external-fixture tests in 31 files remain skipped.
  Evidence: `.forge/rust-rewrite/milestone-3b11b-redactions.log`.

### Milestone 3b11c

- Google Meet, Microsoft Teams and Zoom transcript adapters preserve the owning
  provider algorithms: bounded pagination, completed transcript selection,
  speaker ordering and recurring-meeting occurrence windows. Download URLs use
  the existing HTTPS host allowlist; redirects remain disabled and response
  bodies remain bounded. Source fixtures cover 23 provider scenarios and nine
  exact summary requests without live provider traffic.
- Synchronization claims a fifteen-minute lease and independently acknowledges
  it before credential use. Refreshes and imports recheck the live owner, team,
  exact lease and connection generation. Each import is durable and deduplicated
  by workspace/provider/external ID. An old worker cannot publish against a new
  connection or clear a successor's lease. Recovery publication failure does not
  roll back already committed refreshed credentials.
- Summaries claim a ten-minute lease, enforce transcript and recap bounds, and
  treat transcript text as untrusted user content. The source-derived model
  request disables storage and provides no tools. Recaps, decisions and actions
  publish atomically after current authorization, retention and lease checks;
  failed work is retryable and successful summaries are idempotent.
- Bound HTTP sync and summary endpoints use the same services as the native
  `forge-calls run` operator. The operator requires an explicit environment and
  database target plus complete Calls configuration, sweeps expired transcripts
  first, isolates individual failures, and records durable operational health.
  It reads no dotenv files and changes no scheduler registration. A ninth
  disposable database isolates its global queue from other acceptance fixtures.
- New provider, core, database, recovery, HTTP and real-operator scenarios cover
  source parity, retries, access revocation during external I/O, overlapping
  workers, credential refresh, exact lease cleanup, atomic recap publication,
  independent journal failures and operational health. Full validation pending.
- The initial full gate passed all **653 Rust tests**, **3,013 enabled reference
  tests**, three typechecks, source comparisons and formatting. Clippy rejected
  one complex tuple type in the new sync fixture. It now uses a named SQL row
  type with the same assertions; no application behavior changed. Evidence:
  `.forge/rust-rewrite/milestone-3b11c-initial.log`. Full rerun pending.
- The corrected full gate passed **653 Rust tests**, **3,013 enabled reference
  tests**, three typechecks, source comparisons, formatting and Clippy. The 607
  external-fixture tests in 31 files remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b11c-row-type.log`.

### Milestone 3b12a

- Shared billing contracts preserve commercial plan names, member and upload
  limits, monthly seat pricing, safe-integer bounds, pooled allocations and the
  distinction between Forge-managed usage and user-owned provider costs. Paid
  Calls and Signals remain outside the customer AI pool, matching the source.
- Billing configuration is disabled by default, validates the pinned product
  IDs and provider environment, and restricts application origins. Credential
  configuration has no Debug implementation; failures contain fixed codes.
  Management identity requires a session and workspace owner/admin role.
- The source-derived country catalog preserves all 244 accepted codes and the
  selected EUR commercial region. Read-only billing notices use the existing
  subscription-access decision and exact source copy.
- Calendar policy preserves UTC time, original month-day anchors and half-open
  usage windows through short months and leap years. Replacement payment timing
  cannot move the usage anniversary or restart checkout grace. Trial expiry and
  paid-to-free transitions carry committed capacity without granting another
  allowance or creating a charge.
- Usage authority reuses the existing read-time subscription policy for trial,
  paid, grace and free states, rejects unreconciled identities/periods, and binds
  downgrade transitions to their original effective time. Six fixture suites
  cover 4,951 cases generated directly from the owning TypeScript functions.
  Exact FX/invoice arithmetic, durable billing state and provider I/O remain
  subsequent milestones.
- Full gate passed **659 Rust tests**, **3,013 enabled reference tests**, all
  three TypeScript typechecks, source fixtures, formatting and warning-free
  Clippy. The 607 external-fixture tests remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b12a-initial.log`.

### Milestone 3b12b

- Usage-time currency conversion preserves the original ECB snapshot and exact
  rational values. Integer intermediates avoid floating-point currency math;
  reservations round up and settlements round half up. Missing, stale, future,
  malformed and zero quotes fail closed when conversion is necessary.
- Budget admission keeps included USD allowances separate from invoice-currency
  caps. Paid overage requires explicit trusted payment authority and consent;
  trial, free, user-owned provider usage and paid Calls/Signals retain the owning
  source's policy. Exhausted caps cannot admit even a zero-cost reservation.
- Currency changes round the carried cap down and committed capacity up, retain
  original usage periods, preserve historical charges and grant no new payment
  authority. Disabled overage remains disabled.
- Invoice planning revalidates frozen settlement records and sums exact fractions
  with arbitrary-precision integer arithmetic before rounding the cumulative
  minor-unit total once. Prior delivery is subtracted, duplicate usage and altered
  conversions are rejected, and credit reconciliation remains explicit. Batches
  are bounded to 10,000 records and denominators to 1,000 digits. Single-event
  Polar acknowledgements must prove exactly one insertion or duplicate.
- Six comparison suites cover 2,897 cases from the actual owning TypeScript
  functions, including both batch-limit boundaries and rational precision limits.
  Durable ledger writes and provider delivery remain subsequent work.
- The initial full gate passed 664 Rust tests and all 3,013 enabled reference
  tests and three typechecks, but one new comparison suite exposed acceptance
  of an FX observation timestamp without seconds. The owning Zod 4.6.5 validator
  rejects that value. Rust now requires seconds and valid offset ranges; the
  source fixture is unchanged. The comparison runner collects all mismatches
  within each suite so one failure cannot hide later cases.
  Initial evidence: `.forge/rust-rewrite/milestone-3b12b-initial.log`.

- The timestamp correction passed all 665 Rust tests, all source fixtures,
  formatting, Clippy and three typechecks. The original JavaScript suite then
  encountered seven failures and two worker-start timeouts during a run spanning
  recorded macOS Deep Idle intervals. Its reported test durations reached over
  900 seconds against 5-second timeouts. No application code or test deadlines
  were changed for this interruption. The complete rerun with command-scoped
  idle sleep prevention passed, including every previously failing test file.
  Interrupted-run evidence: `.forge/rust-rewrite/milestone-3b12b-timestamps.log`.

- Final full gate passed: 665 Rust tests, 3,013 enabled reference tests, all three
  TypeScript checks, source fixtures, formatting and Clippy. The 607 external
  fixture tests remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b12b-awake.log` (exit 0).

### Milestone 3b12c

- Internal trial commands serialize on the workspace, recheck the live verified
  session and membership before replay, retain one immutable tier/window/grant,
  reject paid history and atomically publish entitlement and audit records.
  Cleanup preserves the original grant and cannot overwrite a paid conversion;
  read-time access expiry remains independent of cleanup.
- Internal usage admission locks current authority, private thread ownership,
  server-capable native model connection, available catalog and active member
  capacity before admitting a cost reservation. Period materialization, run,
  reservation, initial event and audit commit together. Request hashes preserve
  source field order and caller UUID spelling. No paid overage is inferred.
- Settlement retains the full exposure for uncertain outcomes, releases only
  confirmed no-charge usage, records overruns as reconciliation-required and
  binds retries to immutable event receipts. Provider-owned costs remain outside
  the workspace pool. Retaining/deleting the run cannot rewrite its payer or
  historical settlement.
- Trial expiry and paid-to-Free transitions attach existing commitments to the
  original Free anniversary, including late settlements. Grace retains the
  original paid account. Late downgrade processing cannot move old debt into a
  later allowance period; ordinary renewal leaves old runs in their old account.
- Eight grouped PostgreSQL acceptance tests exercise races, replay conflicts,
  live revocation, failed audit rollback, immutable history, capacity, renewal,
  grace and carryover. A separate journal test covers preparation failures and
  committed trial/admission/settlement receipts after publication failure.
  The owning Neon-only reference fixtures retain their original target guards.
- These commands preserve the reference's internal release gate. No new browser
  action or live usage pipeline is enabled. Payment projection/provider adapters
  remain subsequent work.

- Full gate passed: 674 Rust tests, 3,013 enabled reference tests, all three
  TypeScript checks, source fixtures, formatting and Clippy. The 607 external
  fixture tests remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b12c-initial.log` (exit 0).

### Milestone 3b12d

- Provider-verified subscription observations produce an ordered, closed command
  set. State hashes retain the original schema field order and legacy cancellation
  compatibility. Version conflicts, binding conflicts and event replay semantics
  match the owning application. Termination and unsupported pauses remain
  restrictive even when old observations arrive late.
- Paid upgrades require usable order proof; unpaid upgrades and early downgrades
  preserve the purchased contract and its clocks. Failure retries retain the
  earliest failure and cannot revive refunded paid proof.
- Refunds preserve frozen provider identifiers and ISO strings, distinguish full
  and partial refunds, and restore Starter access only with verified base-period
  proof. Repeated events cannot rewrite refund history.
- The store serializes transitions per workspace and commits entitlement, audit
  and event receipt mutations through the recovery journal. SQL identifiers come
  from a closed mapping; values remain bound and omitted columns retain defaults.
- Source comparisons execute the actual owning TypeScript transaction functions
  against a deterministic command recorder. This recorder is not database
  qualification: separate disposable PostgreSQL tests exercise concurrency,
  uniqueness constraints, live membership, rollback and recovery failures.
- These remain internal sinks for verified provider adapters. No browser payment
  authority, live provider effects or cutover is enabled by this milestone.

- Full gate passed on the first run: 684 Rust tests, 3,013 enabled reference
  tests, all three TypeScript checks, source fixtures, formatting and Clippy.
  The two new comparison suites cover 925 owning-source cases; seven grouped
  PostgreSQL acceptance tests and one recovery test also passed. The 607 external
  fixture tests remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b12d-initial.log` (exit 0).

### Milestone 3b12e

- Billing cancellation and plan-change contexts retain first-party identity and
  live owner/admin checks, current provider binding and paid access. Accepted
  memberships count across all roles; invitations do not become billable seats.
- Verified currency requests retain their original month anchor, seven-day
  checkout grace, current seat quote and immutable request identity. Supersession,
  withdrawal and legacy anchor capture are atomic with audit/receipt writes.
  Retries recheck current access; these intents never schedule a provider change.
- Upgrade-refund renewal contexts bind the verified marker, current period and
  paid-order revision. Confirmations preserve event identity and record only
  audit/receipt effects, never entitlement changes or a new allowance.
- Three owning-source comparison groups cover 773 cases. Seven PostgreSQL groups
  cover concurrency, live authority, quotes, immutable anchors, stale revisions,
  audit rollback and membership-capacity locking. Recovery checks exercise both
  preparation and post-commit publication failures.
- All entries remain internal; provider I/O, public enablement and cutover remain
  subsequent work.

- The initial gate passed all 773 new source comparisons, all 33 recovery tests,
  source fixtures, formatting, Clippy and three typechecks. One PostgreSQL test
  expected the wrong rejection code for a one-day renewal-end shift: the owning
  monthly policy accepts it as a candidate anchor, then the paid-binding check
  rejects it as `BILLING_CURRENCY_CONTEXT_CHANGED` (source fixture case 762).
  The acceptance test now checks that exact rejection and adds a separate
  two-month span for `BILLING_ANCHOR_RECONCILIATION_REQUIRED`. No application
  behavior was changed for this correction.
- Three original JavaScript UI tests timed out during a run overlapping macOS
  maintenance sleep/DarkWake cycles. Their existing 5/10-second deadlines remain
  unchanged. The full gate must pass again after the test correction. Initial
  evidence: `.forge/rust-rewrite/milestone-3b12e-initial.log` (exit 1).

- The corrected full gate passed: 695 Rust tests, 3,013 enabled reference tests,
  all three TypeScript checks, source fixtures, formatting and Clippy. All three
  previously timed-out JavaScript files passed unchanged. The 607 external fixture
  tests remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b12e-correction-awake.log` (exit 0).

### Milestone 3b12f

- Provider observations verify all active catalogue prices, required nullable
  lifecycle fields, exact customer/subscription binding and restrictive pauses,
  cancellation and termination before producing a subscription snapshot.
- Invoice evidence retains exact safe-integer checks, signed balance arithmetic,
  current-period allocation and non-refunded payment proof. Refund observations
  validate full/partial status and period/upgrade allocation. Starter basis
  searches and paid upgrade searches stop after three pages.
- The native Polar adapter matches the installed 2026-10 SDK's origins, version
  header, paths, repeated query keys and JSON bodies. Requests use fixed approved
  endpoints, 15-second deadlines, no redirects or retries, bounded response
  bodies and generic transport errors without provider content or credentials.
- Checkout and portal adapters preserve the source's injected live-context seam.
  Checkout rechecks authority, country and seats after catalogue I/O; portal
  rechecks authority before returning the hosted URL. Redirects remain pending
  and grant no access. No billing-country persistence or public route is invented.
- Subscription and order-paid reconciliation always retrieve current provider
  data and publish through the existing transactional store sink. Missing paid
  proof cannot invent proof; unsupported resumes remain restrictive.
- Source-generated comparisons cover the owning validators, checkout/portal,
  reconciliation request sequences and actual installed SDK request formatting.
  Live provider qualification and refund/renewal/webhook orchestration remain
  subsequent work. Full milestone gate pending.

- The initial gate passed all source-fixture checks, formatting and three
  TypeScript checks. Clippy reported test-module placement and an unchecked
  fixture read length; both fixture issues are corrected. Disposable PostgreSQL
  setup was denied by the execution sandbox, so Rust/reference suites did not
  run in that attempt. The full gate must be repeated with local fixture access.
  Initial evidence: `.forge/rust-rewrite/milestone-3b12f-initial.log` (exit 1).

- The corrected full gate passed: 708 Rust tests, 3,013 enabled reference tests,
  all three TypeScript checks, formatting, Clippy and source-fixture checks.
  The new comparisons cover 2,409 owning-source/installed-SDK cases; the real
  PostgreSQL integration also passed. The 607 external fixture tests remain
  skipped. Evidence: `.forge/rust-rewrite/milestone-3b12f-correction.log` (exit 0).

### Milestone 3b12g

- Native plan, seat, cancellation and currency-intent adapters preserve the
  owning service's live authority checks and current/renewal quantity boundaries.
  Provider updates are limited to the source-owned PATCH bodies and are never
  automatically replayed after an unknown response. Refund renewal re-reads the
  provider and durable revision before confirming a scheduled Starter renewal.
- Signed Polar webhook ingestion is independently default-off and uses the
  pinned SDK's exact signature, timestamp, event identity and decoding behavior.
  Event content identifies the resource; current provider reads establish facts.
  Refund restrictions commit before renewal effects or missing-base errors, so
  retries can recover evidence without repeating accepted provider mutations.
- The fixed-origin ECB reader bounds XML bytes, rejects DTD/entities, preserves
  JavaScript whitespace/date semantics and verifies rate freshness. Replacement
  verification joins order, checkout, subscription, calendar and live context
  proof and produces a read-only plan; it performs no subscription cutover.
- The authenticated billing summary shares the persisted access policy, counts
  all accepted membership roles and publishes only the owning five summary
  fields. Billing enablement and explicit workspace rollout are required.
  Replacement context requires live admin authority, current subscription
  binding and an explicit original billing anchor.
- Source-generated comparison fixtures and PostgreSQL/HTTP acceptance checks
  are assembled for the full milestone gate. Live provider qualification, React
  integration, Tauri host and migration rehearsal remain later milestones.

- The initial gate passed source fixtures, formatting, the original JavaScript
  suites and all three TypeScript checks. Rust compilation found a private-core
  validator reference in the new summary read. It now uses the existing public
  billing instant validator, whose regex and date parsing are identical. No
  validator behavior was loosened. Rust tests did not execute in this attempt;
  the complete gate must pass again. Evidence:
  `.forge/rust-rewrite/milestone-3b12g-initial.log` (exit 1).

- The next complete gate passed 727 Rust tests, all 3,013 enabled JavaScript
  tests, all three typechecks, source fixtures, formatting and Clippy. One
  webhook comparison found an incorrect UTF-16 length check: the installed
  Zod 4.6.5 validator counts Unicode code points. The correction preserves that
  source behavior and adds emoji and combining-character boundary fixtures.
  All six new billing read PostgreSQL groups and the composed signed-refund
  recovery test passed. The 607 external fixture tests remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b12g-correction.log` (exit 1).

- The corrected complete gate passed: 728 Rust tests, 3,013 enabled reference
  tests, all three TypeScript checks, formatting, Clippy and source-fixture checks.
  This milestone adds 974 owning-source comparisons and ten additional SDK wire
  cases, including 163 signed-webhook cases. PostgreSQL billing reads and composed
  refund recovery passed. The 607 external fixture tests remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b12g-unicode.log` (exit 0).

### Milestone 3b13a1

- Ordinary `ask_question` requests retain the existing React composer flow.
  Closed schemas, request defaults, option matching and typed results have 266
  comparisons generated from the installed EVE implementation. Option IDs take
  precedence over labels and numeric indices; one reply is evaluated against
  every pending ordinary question. Unmatched questions produce ignored results.
- The engine persists a question batch before yielding. Question answers have
  separate typed receipts; even a UUID-shaped question ID cannot receive a
  boolean tool approval. Remaining queued calls retain their ordinary execution
  and authorization checks. Cancellation retains questions but prevents unrelated
  cancelled calls from executing in the successor.
- Native admission consumes the private batch under the conversation-head lock.
  The successor, answer events, parent consumption receipt and worker fence share
  one transaction. Identical retries reuse the saved result; competing, foreign
  or stale admissions cannot consume the batch. Old application waiting rows
  remain unchanged, matching the reference application.
- The adapter certifies a question wait only after the full runtime batch is
  drained. Coordinator checkpoints compare the expected cursor before replacing
  it, preventing an older stream from restoring an obsolete conversation head.
  HTTP recovery preserves opaque question IDs and suppresses consumed or
  cancelled prompts without discarding their private history.
- PostgreSQL and HTTP acceptance cases cover restart, duplicate delivery,
  conflicting siblings, scoped admission, cancellation, original approval
  separation and subsequent composer turns, qualified by the complete gate below.
  Mixed question/required-input batches, deferred messages and resuming the
  original approval through a newer cursor remain milestone 3b13a2; child-agent
  question routing belongs to 3b13b. No new question UI or public answer API is
  introduced.

- The first complete gate passed source fixtures, formatting, 3,013 enabled
  reference tests and all three TypeScript checks. Rust compilation stopped in
  the new schema comparison test because the validator function table had an
  unspecified return type. Direct typed dispatch replaces that table; validation
  behavior and assertions are unchanged. Rust tests did not execute in this
  attempt. The 607 external fixture tests remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b13a1-initial.log` (exit 1).

- The corrected complete gate passed: 748 Rust tests, 3,013 enabled reference
  tests, all three TypeScript checks, documentation tests, formatting, Clippy and
  source-fixture checks. All 266 new source comparisons passed, together with
  twenty added Rust test groups covering the engine, private PostgreSQL journal,
  runtime HTTP, native adapter and application coordinator. The 607 external
  fixture tests remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b13a1-correction.log` (exit 0).

### React and Tauri integration direction

The retained UI currently has 110 server-function calls across 38 production
modules and 27 API route files. Preserve their exported call shapes and React
consumers while adapting their transport to typed, same-origin Rust endpoints.
Do not emulate generated TanStack RPC identifiers. Explicitly map auth bootstrap,
feature snapshots, default home, team-route state, ChatGPT status and promoted
release reads before removing their TypeScript server dependency.

SPA output is already configured. Preserve the components, styles, route tree,
loaders and providers while separating browser delivery from Start server
functions, Nitro, workflow and other server-only dependencies. Qualify login,
direct-link refresh, workspace switching, file upload, agent streaming and
session races against the Rust service. The original server remains available
for behavioral comparison until its replacement is verified.

Implement the existing ForgeHost/window.forgeDesktop interface using Tauri
commands and events. Preserve windows, menus, navigation, theme, dock badge,
notifications, clipboard and deep links. The existing packaged app loads an
approved HTTPS application origin; the migration does not introduce an offline
application requirement. Scope the native bridge to the intended app origin.

Port the browser/desktop authorization exchange, initiating-window binding,
secure cookie adoption, session restoration and offline sign-out behavior.
Retain compatibility with the existing Rust desktop-auth endpoints; browser
Electron proxy helpers also require adaptation. Port local Codex discovery,
process supervision and app-server behavior with the existing run-scoped
approval, cancellation, callback and attachment limits.

Adapt updater artifacts and release metadata for Tauri while preserving release
promotion and pause policy. Packaged acceptance must cover sign-in and manual
codes, restart recovery, deep links, local-runtime cleanup, update behavior and
the existing React UI on the macOS webview. Public signing/distribution and
production promotion remain separately authorized release operations.

### Milestone 3b13a2

- Preserve the owning EVE required-input semantics: collect mixed approval and
  question batches, queue unmatched composer deliveries, merge partial explicit
  answers, consume deferred input once, and convert stale interactive replies
  into the owning source informational message. Text-only composer input stays
  a string; attached content remains an array and does not text-match questions.
- Add 492 owning-source comparisons for resolution, coalescing, cancellation,
  required classification, sequential flows and stale responses. Historical
  tool approval metadata survives private history and is omitted from model wire
  requests. Canonical Forge capability grants remain bound to the original run.
- Separate conversation delivery head from execution owner in private journal
  migration 0006. Completed deferred deliveries cannot acquire worker resources.
  Canonical response receipts persist stream boundaries and generations; exact
  retries do not reapply input or reclaim an execution after newer deliveries.
  Original-run responses use the latest session history with that run's fresh
  credentials, cumulative usage and request provenance.
- Extend the compact native cursor with trusted conversation proof and delivery
  completion. Completed app runs can receive another pending canonical answer;
  duplicate completion receipts settle their state without duplicating usage.
  Cancelled/failed canonical resumption remains fenced. New composer turns can
  continue terminal owners using private admission proof.
- Recover a definite same-head stale-generation rejection with scoped metadata
  and one exact admission retry. Definite rejected admission rolls its checkpoint
  back with CAS; unknown outcomes preserve the original recovery checkpoint.
- Acceptance coverage spans source fixtures, engine, PostgreSQL ownership and
  receipt transactions, private HTTP, and hosted app coordination. React
  integration, Tauri host, native child agents, and final qualification remain
  later milestones.

- Initial full gate: source comparisons and formatting passed; 3,013 enabled
  JavaScript tests and all three typechecks passed (607 external fixtures remain
  skipped). Rust test compilation stopped because the new serializer regression
  called private `build_for`; Clippy also caught an unused binding. Correct the
  regression to exercise public `build` with a provider-bound channel and remove
  the unused binding, then rerun the entire gate. Initial evidence:
  `.forge/rust-rewrite/milestone-3b13a2-initial.log` (exit 1).

- The first correction gate passed Clippy, source comparisons and formatting,
  766 Rust tests, all 3,013 enabled JavaScript tests and three typechecks. Four
  Rust test cases needed the same message normalization used by the engine: two
  expected stored string content in the model-facing prompt, and two passed raw
  history directly to the model serializer. All new private HTTP, ownership,
  receipt, native adapter and hosted coordinator cases passed. Evidence:
  `.forge/rust-rewrite/milestone-3b13a2-correction.log` (exit 1).
- Upgrade review found that saved a1 cursors lack the new conversation proof.
  Enrich a legacy approval resume from scoped private metadata in memory, then
  save only after a successful current-delivery acknowledgement. Metadata failure
  must leave the saved cursor intact. This correction remains inside 3b13a2.
- The recovery gate passed all 772 Rust tests, 3,013 enabled JavaScript tests,
  all three typechecks, source comparisons, formatting and Clippy. The 607
  external-fixture checks remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b13a2-recovery.log` (exit 0).
- Concurrent-delivery review found that another approval on the same active run
  could advance its application stream epoch before native delivery accepted it.
  Reject pending native approvals before mutation whenever the thread has an
  active run, including a successor created before its first saved cursor. Keep
  waiting and certified completed continuations available. Rejected/superseded
  private retries must also leave an existing local stream owner intact; only a
  validated current-delivery acknowledgement and successful checkpoint CAS can
  take ownership.
- Final ownership gate passed all 774 Rust tests, 3,013 enabled JavaScript tests,
  three typechecks, source comparisons, formatting and Clippy. The new tests
  cover active and newly created successor runs, rejected/superseded/malformed
  receipts, failed checkpoint saves, and intentional exact-retry takeover.
  All 2,927 tracked files were unchanged during the gate. The 607 external
  fixtures remain skipped. Evidence:
  `.forge/rust-rewrite/milestone-3b13a2-ownership.log` (exit 0).

### Milestone 3b13a3 scope

The owning app accepts a canonical approval for an older run while a newer run
is generating. EVE buffers the delivery until a turn boundary. The current
native coordinator safely rejects it before creating the canonical grant;
porting the queue is still required before child execution and UI integration.

Implement durable queued intent, ordered/coalesced input, fresh authority at
handoff, cancellation/expiration and process recovery without interrupting the
active run or replaying its effects. Owning-source coalescing retains the first
delivery ID and the last supplied auth. Preserve exact run-bound grants and
private event receipts; do not copy the source adapter's shared-stream race that
can attribute another run's remaining events to the approval delivery.

Implement this in two substantial checkpoints, each followed by the full gate:

- **3b13a3a:** private durable intent queue, FIFO coalescing, exact delivery and
  execution-owner boundaries, frozen handoff receipts, fresh-authority activation,
  cancellation settlement and a typed managed native adapter. Keep the existing
  unmanaged protocol available while preventing it from bypassing managed work.
- **3b13a3b:** atomically record app delivery intent with canonical decisions;
  drain runtime events independently of the HTTP reader; fence app persistence
  with a durable delivery claim; commit terminal state and drainage before runtime
  acknowledgement; reopen the activation run before execution. Authenticated
  thread/run replay can recover unfinished work after process restart, preserving
  execution scopes and loop bindings. No credentials or startup authority
  references are persisted. Read-only callers do not acquire execution authority.

The retained React client's recovery logic also needs its planned 4a adaptation:
an older waiting/completion event must not mark a later delivery on the same run
as settled. The existing UI code and design remain the frontend implementation.

### Milestone 3b13a3a implementation

The private protocol separates accepting an immutable input intent, acknowledging
an exact drained delivery, preparing a frozen FIFO prefix, and activating that
prefix with freshly authenticated execution authority. Delivery identity and
execution ownership are recorded separately, including when a composer delivery
finishes while an older run still owns pending questions. None of the first three
operations starts a worker or changes the current execution's credentials.

Managed delivery starts on a fresh native conversation. An existing unmanaged
conversation keeps its existing protocol; changing its mode is rejected without
mutation because old snapshots do not prove the original model selection needed
for queued authority handoff. The 3b13a3b app integration must select protocol per
thread instead of treating the adapter's queue capability as migration authority.

The managed adapter emits public events followed by a certified `Parked` frame.
Its caller must commit the final cursor and app state before acknowledging that
boundary. A raw completion or cancellation event alone does not certify drainage.
Exact activation retries retain their delivery receipt; later activations on the
same run receive distinct terminal event identities.

Acceptance scenarios cover queued replies during a successor's model call,
immutable prepared prefixes, exact retries, provider/authority handoff, and
cancellation before the successor's model result is committed. Cancellation
retains committed results and usage while closing unfinished cancelled tools;
an ambiguous in-flight effect cannot be replayed by a later approval. This is an
explicit adaptation to the native engine's earlier persistence boundary.

The first verification run paused on November 13 after three Rust test failures.
Two token fixtures requested a lifetime below the signing helper's minimum.
The partial approval test also expected another waiting event after the delivery
completed. The corrected test checks both the terminal event and the pending
input that survives replay.

On November 28 the full gate passed with 793 Rust tests, Rust documentation
checks, 3,013 enabled JavaScript tests, and three workspace typechecks. The
JavaScript suite skipped 607 tests. All 2,936 source files matched the snapshot
taken before verification. The local log is
`.forge/rust-rewrite/milestone-3b13a3a-resumed.log`.

### Milestone 3b13a3b implementation

A fresh native conversation records each submitted turn and each accepted approval
in the application database. A background worker reads the native event stream and
commits it independently of the browser connection. The HTTP response follows
the persisted events for the submitted delivery. A later authenticated read can
restart delivery after a server restart. The coordinator checks the caller's
current authority before driving work and checks the original reviewer's authority
again for a shared loop.

Install the private application schema with `forge-hosted migrate` and verify it
with `forge-hosted verify`. Both commands require an explicit `DATABASE_URL` and
`FORGE_ENVIRONMENT`. The web and loop servers verify the schema when configured
with the managed native runtime. The private runtime database also requires its
existing migration command to install version 8, which records cancellations
that arrive ahead of a delayed start. Include both the public and `forge_hosted`
schemas together when backing up the application database. The private runtime
has its own journal and backup target.

Loop delivery uses the existing claim and original deadline. When a cancellation
replaces a claim, the old worker loses the ability to publish a result or settle
the occurrence. Recovery reconstructs the displayed result from persisted events
so that replaying a text delta cannot append it twice.

The full milestone passed with 803 Rust tests, 3,013 enabled JavaScript tests,
three TypeScript checks and 607 skipped JavaScript tests. All 2,947 source files
matched the snapshot taken before the gate. The local log is
`.forge/rust-rewrite/milestone-3b13a3b-3.log`. The managed HTTP stream closes
after the application has acknowledged its own durable delivery.

### Milestone 3b13b implementation

The native root agent can delegate a one-shot task using the existing `agent`
tool. A child starts with its own message history, file read records and token
allowance. The application run continues to own model and capability access.
Sibling tasks can execute concurrently. The native journal persists their
individual checkpoints and returns results to the parent in call order.
A nonempty output schema adds the child-only `final_output` tool.

The parent projects requests for human input and records child usage under the
application run. Its ordinary event stream contains the parent's answer and
tool results. Child model deltas and private transcripts stay in the runtime.
When the parent has already provisioned a workspace, its children borrow the
same session. A child cancelling a command addresses that command's provider
ID. A restarted worker restores unfinished operations under the current lease.

The worker checkpoints cumulative token and cache counts as the model provider
reports them. Each physical request records only the increase since its last
report. A retry after a worker restart can incur a separate charge. Private
compaction keeps its existing accounting rules.

Sandbox code and program inputs use temporary directories reserved by the
runtime. Cleanup targets the provider session that accepted the files. When a
replacement session restores a snapshot, it checks and removes abandoned
runtime directories before making the workspace available.

A review of the commit against the installed EVE runtime found no gaps. Only the
root agent receives `agent`, and only a child with a nonempty output schema
receives `final_output`. Each sibling receives an equal share of the remaining
session tokens, rounded down. A child that finishes without a valid structured
result returns the owning runtime's schema failure message. The new tests
cover concurrent siblings, call-order results, child questions and
approvals, budget extension and refusal, acknowledgement loss, usage deltas,
shared sandbox commands and abandoned staging cleanup. The 39 source
comparisons for the tool input and structured output pass.

The first two gate attempts did not reach the test suites. The shell had no
locale, so Postgres 17 refused to start, and the Rust runner then deadlocked
on a psql pipe under the system Python 3.9. Later attempts set `LC_ALL` and used
Python 3.12. Neither change touches the repository. The local logs are
`.forge/rust-rewrite/milestone-3b13b-locale.log` and
`.forge/rust-rewrite/milestone-3b13b-pipe.log`.

The third attempt passed all source fixtures, formatting, Clippy, 822 Rust
tests and all three TypeScript checks. Its reference stage could not start
because another session was holding the fixed fixture ports. The local log is
`.forge/rust-rewrite/milestone-3b13b.log` (exit 1). A standalone reference rerun
passed 2,996 tests and skipped 607. Thirteen tests in four unchanged React UI
files hit their 5-second Vitest timeout while the 10-core machine had a load
average above 45 from other sessions' builds. Every failure was a timeout, and
the deadlines are unchanged. The local log is
`.forge/rust-rewrite/milestone-3b13b-reference-load.log` (exit 1).

No further gates run from this branch. One integration session merges this
work with the other open rewrite PRs and runs a single full gate once the
machine is quiet. 3b13b stays in progress until that gate passes.

### Milestone 3b

The 3b scope is complete against the baseline reference. This closing review
compared every 3b sub-milestone (3b1 to 3b13b) with the reference server and
with `rust/reference-inventory.json`. No in-scope behavior was left unported,
so this closing step changes no code. Its gate is the 3b13b gate above, run on
the same commit.

- Routes: every reference API route in the 3b scope has a Rust handler. These
  are `/api/agent/$`, `/api/billing/polar/webhook`, `/api/calls/oauth/callback`,
  `/api/loops/webhooks/$loopId`, `/api/internal/issue-retention`,
  `/api/internal/loops` and `/api/internal/sla-jobs`. Each agent resource in the
  reference handler has a Rust branch with the same method: threads, thread
  events and preferences, runs, run events and cancellation, approvals, local
  runs, local ingest, local tool calls, artifacts, models, connections and
  diagnostics. The attachment upload route returns the same 410
  `DIRECT_UPLOAD_REQUIRED` response.
- Jobs and retention: the native operators cover durable jobs and workflow
  retention (`forge-jobs`), agent retention and product retention with expired
  desktop drafts (`forge-retention`), issue retention, SLA breach jobs, invitation delivery
  (`forge-invitations`), workflow health (`forge-health`), call sync
  (`forge-calls`) and loop dispatch (`forge-loops`). Each writes the same
  `operational_job_health` heartbeats as the reference scripts:
  `agent.retention`, `product.retention`, `issues.retention`,
  `workflow.health` and `calls.sync`. The Cloudflare loop trigger keeps calling
  the same HTTP contracts, so it needs no port.
- Outbox: at the baseline the reference only writes `command_outbox_events`
  inside command transactions, and issue history reads them back. The Rust
  command paths write the same rows atomically. Outbox delivery is post-baseline
  work (FOR-33) that another session owns.
- Agent execution: the reference agent application area (43 modules) and the
  EVE runtime behavior used by Forge map to 3b5a to 3b5ag and 3b13a1 to 3b13b.
  Feature flags, model routing, model connections, the run-scoped proxy,
  approvals, attachments, artifacts, local runs, hosted and managed native runs,
  questions, queued input and child agents are all covered.
- Billing and calls: 3b11a to 3b11c and 3b12a to 3b12g cover the reference
  billing (42 modules) and calls areas, including the Polar webhook and meeting
  provider OAuth.

Remaining work outside 3b:

- Operations and observability have no milestone. Unported reference pieces:
  the FOR-24 operations monitor and its alert delivery receipts
  (`/api/internal/operations-monitor`), the operations acceptance check
  (`/api/internal/operations-check`), `/api/internal/observability-check`,
  `/api/internal/storage`, `/api/internal/environment`,
  `/api/internal/recovery-key-export` and
  `/api/internal/database-release-rehearsal`. Also unported: the runtime's
  health, environment, operations-inbox and observability channels, the
  `packages/telemetry` event transport, and the offline `objectives:check` and
  `agent:policy:check` evidence tools. The heartbeat writers this monitor reads
  already exist in Rust. This is reported to the orchestrator as its own
  session.
- Desktop release routes (`/api/internal/desktop/releases*`,
  `/api/desktop/updates/darwin/$arch`) belong to 4e.
- Server functions behind the retained React UI belong to 4a.
- Migrating existing EVE conversations into the native journal belongs to the
  cutover work in milestone 5. The reference never deletes EVE agent sessions,
  so the native journal keeps the same no-deletion behavior. Sandbox snapshots
  expire through the provider's snapshot retention settings.

### Milestone 3b14 implementation

This milestone merges `main` from baseline `ac2f7eb` and ports its server
features to Rust: FOR-33, FOR-65, FOR-68, FOR-69 and the production
migration-receipt check `79f238e`. The website commits `b823c33` and `5119aba`
were merged but have no server behavior to port. Main's
`0075_agent_auto_connection_preference.sql` collided with the shared-inbox
migration of the same number, so the merge renumbers it to
`0079_agent_auto_connection_preference.sql` and adds its snapshot and journal
entry. `rust/reference-inventory.json` now lists 80 migrations and 127 routes.
`scripts/test-reference-postgres.py` adds isolated reference fixtures for the
outbox, inbox, recurring and rollover suites.

Outbox delivery (`forge_store::jobs::outbox`) schedules one job per event and
consumer. Each job checks a version-bound receipt before calling the provider.
If the provider lookup is ambiguous, the job moves to reconciliation instead of
delivering again. Once the retry budget runs out, the job is dead-lettered; an
operator can resolve or replay it. A changed identity, version or payload also
dead-letters the job. A worker that loses its lease cannot publish its receipt.

The shared inbox activates once without backfilling history. It fans out in
bounded recipient batches and re-checks access before each insert. Subscribed
comments and direct mentions group into one activity, and the direct reason
wins. Reads use repeatable-read isolation and hide items whose team, comment or
membership access has been revoked. Cursors are bound to the workspace, user
and session that created them.

Recurring issues use the `recurringIssues` rollout. A schedule creates its first
issue as soon as it is saved. Duplicate saves with the same command key share
one schedule. Dispatch creates only the latest due occurrence after downtime.
Occurrences that are disabled or fall before activation are recorded as
skipped and are not backfilled. Each generation runs as the
`recurring:{schedule}` principal and goes through the canonical issue command,
including the owner's current membership and team access. If the owner loses
access or the template becomes invalid, the schedule pauses until an admin
takes ownership. Rows that predate the feature stay inactive until they are
explicitly activated.

Cycle close uses the `cycleRollover` rollout. When a cycle ends, one closure
receipt freezes its counts and history in a single transaction. That
transaction also carries open issues into the next window, creating the window
if it is missing. Teams that opt out of carryover keep that setting for older
clients. Closed cycles reject new issues with `issues_cycle_closed`.
`POST /api/workspace/inbox`, `POST /api/internal/inbox-delivery` and
`GET /api/internal/cycle-rollover` match the source authentication and
response shapes. `forge-production-schema` blocks promotion when the database's
migration receipts do not match the source manifest.

Deliberate deviations: the outbox port includes `health()` but not the monitor
alert dispatch. The AT-01 SIGKILL child-process cases are covered by
in-process lost-worker leases. Reference daylight-saving occurrences are covered
by the shared calendar fixture rather than by Postgres cases. A carryover change
while rollover is off returns a 400 `IssueRejected`, and a stale recurring
delete stays 409 `TemplateConflict`. Recurrence instants now reject local years
outside 1000–9999, matching the source's `Intl` re-parse. The reference
template fixture covers that edge.

New tests: 29 Postgres acceptance tests (8 recurring, 7 cycle rollover, 6
outbox, 8 inbox) in an isolated `forge_rust_post_baseline` database. There are
also 4 worker-handler tests, 6 schema-readiness unit tests and an updated
recurring template acceptance test. The gate log is
`.forge/rust-rewrite/milestone-3b14-exit1.log`.

Gate result: `bun run rewrite:verify` exited 1. The inventory, reference-fixture,
rustfmt, Clippy and TypeScript checks passed. `scripts/test-rust-postgres.py`
passed 862 Rust tests with 0 failed. `scripts/test-reference-postgres.py` could
not start: another session's reference run held its fixed ports 55444, 56464
and 56525. After those ports were freed, the reference suite ran on its own
(`.forge/rust-rewrite/milestone-3b14-reference-postgres.log`, exit 1). It
reported 3019 passed, 14 failed and 607 skipped JS tests at a load average of
about 55. All 14 failures were timeouts in React component suites and
`recovery.test.ts`; none of those files change on this branch. The 8 failing
files passed when rerun with `--testTimeout=60000`
(`.forge/rust-rewrite/milestone-3b14-js-rerun-timeout.log`: 87 of 88, then
`review-detail.test.tsx` 7 of 7). The 607 skipped tests are the existing
environment-gated suites. An earlier run that failed Clippy and hit the same port conflict is kept in
`.forge/rust-rewrite/milestone-3b14-port-conflict.log`.

`scripts/test-reference-postgres.py` now takes a machine-wide `flock` on
`forge-reference-postgres.lock` in the system temporary directory. Concurrent
gates queue and print the holder's process ID; the kernel releases the lock on
any exit. While holding the lock, the script also waits for the fixed ports to
be released by runs from checkouts without the lock. It never connects to
their listeners, and neither wait has a timeout. The ports and the reference
suites' dedicated-database guards are unchanged from `main`.

Later runs, all still exit 1:

- `.forge/rust-rewrite/milestone-3b14-sigterm.log`: another session's `pkill`
  stopped this run during the Rust tests (exit 143). Before that,
  `forge-agent-runtime`'s
  `private_schema_upgrade_preserves_existing_runs_and_rejects_changed_migration_digests`
  failed once because `DROP DATABASE` raced a closing connection. This branch
  does not change that crate.
- `.forge/rust-rewrite/milestone-3b14-port-busy.log`: 862 Rust tests passed,
  0 failed. The reference step stopped on a port held by a run without the
  lock, before the port wait existed.
- `.forge/rust-rewrite/milestone-3b14-busy-timeout.log`: 862 Rust tests passed,
  0 failed. The reference step queued for the ports, then ran 3640 JS tests:
  3032 passed, 1 failed and 607 skipped. The failure was a 5000 ms timeout in
  `project-dialog-concurrency.test.tsx`, which this branch does not change. The
  load average was about 60 on 10 cores.

The milestone has no clean gate run yet. At the orchestrator's request, a
single integration gate will run on a quiet machine instead of further
per-session reruns.

### Milestone 3b15

This milestone ports operations and observability to Rust. It also merges the
3b14 branch (PR 72) and adds the outbox alert dispatch that 3b14 left out.

Built:

- `forge_core::operations`: the telemetry event contract and transport, service
  configuration validation, the operator check, monitor policy evaluation,
  readiness, the release-rehearsal plan, objectives and agent policy. Every
  event name keeps the source `forge.` prefix.
- `forge_store::operations::MonitorStore`: `operational_metric_health` and
  `operational_alert_deliveries`. One SQL receipt per alert key makes delivery
  idempotent: a failed send stays retryable, a delivered alert is not
  sent again.
- `/api/internal/operations-monitor`, `operations-check`, `observability-check`,
  `storage`, `environment`, `recovery-key-export` and
  `database-release-rehearsal`, with the source methods, authentication and
  response shapes.
- Agent-runtime channels: `/health/live`, `/health/ready`,
  `/internal/environment`, `/internal/operations-inbox` and
  `/internal/observability-check`.
- `forge-objectives` and `forge-agent-policy` binaries for the offline
  `objectives:check` and `agent:policy:check` tools. Their stdout, stderr and
  exit codes match the TypeScript scripts.
- Outbox alert dispatch: when `FORGE_MONITOR_OUTBOX=true`, the monitor reads
  `forge_store::jobs::outbox::health` from 3b14, uses its live `outbox-age`
  sample in place of the stored one, and pages `OUTBOX_DEAD` and
  `OUTBOX_RECONCILIATION_REQUIRED` through the same receipts. Alerts carry
  only counts, never outbox payloads. The configuration also follows the
  merged reference: `inbox.delivery` is a monitored job and telemetry
  operation, and the inbox delivery and cycle rollover flags require their
  secrets.

`rust/crates/forge-core/data/operations-reference.json` is generated from the
TypeScript sources by `scripts/rust-operations-reference.mjs`: 100
configuration cases, 144 probe cases, 48 telemetry events, 44 objectives, 9
policies and 18 CLI runs, among others. The gate runs the exporter in `--check`
mode.

Deliberate deviations and notes:

- Recovery-key export accepts SPKI or PKCS#1 PEM public keys. Tests generate
  throwaway RSA keys and never print key material.
- The OIDC token for internal requests comes from `VERCEL_OIDC_TOKEN`.
- Telemetry is wired only into this milestone's routes.
- The web `/api/health/ready` is unchanged. The runtime does not serve EVE's
  `/eve/v1/health` (milestone 5).
- The root `Cargo.toml` builds `num-bigint-dig` at `opt-level = 3` in dev, so
  RSA fixture generation stays fast.
- The operations acceptance "disconnected" check uses the pool's own connect
  options, so tests never reach the host named in the environment text.

New tests: 13 forge-core tests (reference parity, including the CLI runs), 8
agent-runtime tests and 11 forge-server tests. The server tests use isolated
`for30_*` schemas and a dedicated `forge_rust_operations` database
(`FORGE_RUST_OPERATIONS_TEST_DATABASE_URL`). Local Postgres on macOS needs
`LC_ALL=en_US.UTF-8`; without it the postmaster refuses to start. The gate log
is `.forge/rust-rewrite/milestone-3b15.log`.

Gate result: `bun run rewrite:verify` exited 1. The inventory, all reference
fixture checks (including the new operations exporter), rustfmt, Clippy and
TypeScript checks passed. `scripts/test-rust-postgres.py` passed 893 Rust tests
with 1 failure: `agents_http::local_http_approval_is_canonical_and_streams_the_resolution`
returned 500 at a load average of about 60.

That 500 was a real Postgres deadlock (`40P01`), not a timeout.
`forge_store::agents::delivery::install`, the operator setup for the
`forge_hosted` schema, adds foreign keys to `agent_threads`, `agent_runs` and
`agent_approvals`. Each foreign key took a `SHARE ROW EXCLUSIVE` lock partway
through the transaction. Concurrent agent writes take those tables in other
orders, and Postgres aborted whichever side closed the cycle. In the test
binary, the `configure_native` fixtures run that install while other tests
write. In production, the same thing happens when `forge-hosted migrate` runs
during live traffic, and a user request gets the 500. Repeated `agents_http`
runs under crew load failed 3 of 6 times, always with `40P01`
(`.forge/rust-rewrite/milestone-3b15-agents-http-before-fix.log`). Install now
takes all three locks up front with `NOWAIT`. If any table is busy, it rolls
back and retries with a bounded backoff, so it never waits while holding a lock
and can't join a cycle. After the fix, 10 of 10 runs passed at load averages
between 30 and 96 (`.forge/rust-rewrite/milestone-3b15-agents-http-after-fix.log`;
an eighth attempt was interrupted while compiling). The integration gate on
`691966f`, which ran without this fix on a quiet machine, passed `agents_http`.
`scripts/test-reference-postgres.py` reported 2998 passed, 26 failed and 616
skipped JS tests. All 26 failures were timeouts, and this branch changes no
app or package TypeScript. Rerun with `--testTimeout=60000`, 14 of the 15
non-Postgres files passed
(`.forge/rust-rewrite/milestone-3b15-js-rerun-timeout.log`). The last,
`review-detail.test.tsx`, failed one test on a 1-second `findByText` wait, then
passed when run alone. The timed-out `inbox.postgres.test.ts` case was not
rerun, because it needs the reference Postgres fixtures. The 616 skipped tests
are the existing environment-gated suites. The gate still needs a clean rerun
on a quiet machine.

### Milestone 4a implementation

The retained React app's 110 server-function calls in 38 modules and its 27 API
route files are mapped to Rust in
[rust-rewrite-client-mapping.md](rust-rewrite-client-mapping.md). Exported call
shapes and React consumers are unchanged, and no components, styles or
interactions changed.

Each server function now goes through `serverCall`. It uses the Rust adapter in
the browser when `VITE_FORGE_SERVER_TRANSPORT=rust`; otherwise it keeps the
TanStack Start function as the reference. The typed same-origin transport runs
inside the protected-session fence. Its failures carry the sanitized "The
request could not be completed." message plus the Rust status and code. Refusals
that a server function returned in-band are mapped back in-band. Calls whose
input never carried `workspaceId`/`sessionId` get them from the feature
snapshot, once per protected-session epoch. TanStack RPC identifiers are not
emulated. 109 calls use Rust. `importCanonicalProjectState` has no production
caller and stays on Start.

New Rust contracts:

- **Bootstrap reads:**
  - auth state;
  - feature snapshot (`FeatureRollouts::snapshot`, 15 features);
  - default home;
  - team route state;
  - ChatGPT status;
  - promoted desktop release;
  - started-assignment availability;
  - the thread-summaries gate.
- **Workspace data:**
  - issue detail;
  - issue and comment file attach/detach (`issues.files@1` with creation
    recovery);
  - import preview context;
  - custom emojis (list, add, remove).
- **Account and API:**
  - revoke other sessions;
  - `/api/docs` and `/api/openapi.json` aliases.
- **Corrections:**
  - a disabled profile edit is now 403 `FORBIDDEN` instead of a 500;
  - a synchronous invitation reports `delivery: {state: "sent-synchronously"}`,
    the TypeScript contract.

Agent run recovery no longer settles a delivery on an older event.
`nextRunSettlement` folds run events in sequence order: `run.started`,
`run.created` and `approval.resolved` reopen a run, while waiting, approval and
terminal events settle it. Both the HTTP agent client's stream recovery and the
agent provider's thread recovery use it, so an older waiting or completion event
cannot mark a later delivery on the same run as settled. The provider stops
polling a legacy run whose stored state is no longer recoverable.

`scripts/test-rust-postgres.py` now feeds migration SQL to `psql` from a temporary
file. Under load, piping it into stdin deadlocked: Python blocked writing while
`psql` held an open transaction. This was reproduced twice.

- Rust: 8 HTTP acceptance tests in `client_contracts_http.rs`, plus unit tests for
  emoji input and the default-home resolver.
- React: 5 run-settlement tests, 1 HTTP agent client recovery test, 8 transport
  tests and 9 adapter tests.

Gate evidence:

- `bun run rewrite:verify` passed these checks:
  - all 35 source reference checks;
  - rustfmt and Clippy;
  - the Rust workspace on disposable PostgreSQL: 832 passed, 0 failed;
  - typecheck in all three packages.
- Its reference step did not run. It exited 1 with "Address already in use":
  `test-reference-postgres.py` uses fixed ports, and a parallel session's
  reference run held them. Log: `.forge/rust-rewrite/milestone-4a.log`.
- The reference suites were rerun on their own once the ports were free. Both
  runs had a load average of about 45 from parallel sessions, and neither run
  passed.
  - **Run 1** (`.forge/rust-rewrite/milestone-4a-reference.log`):
    - agent runtime: 37 passed;
    - loop scheduler: 28 passed;
    - app: 2,942 passed, 25 failed, 607 skipped.
  - **Run 2** (`.forge/rust-rewrite/milestone-4a-reference-2.log`):
    - app: 2,959 passed, 8 failed, 607 skipped.
- Almost every failure was a 5-second test timeout or a 1-second `findByText`
  wait. The failing tests differed between runs. Every one of them passed in
  another run, or when rerun with `--testTimeout=60000`
  (`.forge/rust-rewrite/milestone-4a-timeouts-rerun.log`: 85 of 86).
  - The remaining review-demo attachment test fails and passes alternately on
    identical code when run alone.
  - The one assertion failure, SLA `AT-01j4` in run 2, passed in run 1.
  - None of these tests exercise the Rust transport: the Start transport stays
    the default under test.
- The reference step therefore has no green run at this load, and it is not
  recorded as passed. It should be rerun on an idle machine.

### Milestone 4c

`rust/crates/forge-desktop` is a Tauri 2 macOS host for the existing React UI.
It loads the application origin in its windows and implements every
`ForgeHost` / `window.forgeDesktop` method as a Tauri command, so the React code
and `apps/forge/src/host/forge-host.ts` are unchanged. The Electron host stays in
place as the behavioral reference.

- The bridge script `bridge/forge-desktop-bridge.js` is injected into the main
  frame of each Forge window. It installs a frozen, non-configurable
  `window.forgeDesktop` only when the page is on the application origin. Calls go
  through `__TAURI_INTERNALS__.invoke`. A string rejection becomes an `Error`, as
  with `ipcRenderer`. Host events use one Tauri event, `forge:host:event`.
- The native bridge is scoped to the application origin. At startup the host adds
  one capability: remote URL `<origin>/*`, windows `forge-*`, no local pages. It
  grants the 17 generated `allow-forge-*` command permissions plus event
  listen/unlisten. Each command also checks the window label and the webview's
  current origin. It then validates input with the ported zod rules before any
  native effect. Those rules use UTF-16 lengths, JavaScript `trim`, strict
  `decodeURIComponent` and the zod 4 UUID pattern.
- Packaged builds (`custom-protocol`) embed `FORGE_DESKTOP_APP_ORIGIN` at
  compile time. The build script refuses a missing or non-HTTPS origin.
  Development builds use `FORGE_DESKTOP_DEV_ORIGIN` or `http://localhost:3000`.
- Browser sign-in, Codex and updates are later milestones. Their commands exist
  and validate input, but run through placeholder services. The runtime does
  not advertise `browser-auth`, `local-agent-runtimes` or `updates`, so the
  React UI keeps its ordinary in-window sign-in and browser-host behavior.
  `signOut` still broadcasts `auth-signed-out`.
- Commands: `bun run desktop:tauri:dev` and `bun run desktop:tauri:build`
  (`tauri build --no-bundle`). `@tauri-apps/cli` 2 is a root dev dependency.

Parity table:

| Electron capability | Tauri implementation | Test |
| --- | --- | --- |
| `contextBridge` exposes `window.forgeDesktop` (preload.ts) | Main-frame initialization script; frozen, non-configurable global; same 18 keys in the same order | `tauri-bridge-contract.test.ts`: shape, channel→command map, arguments, errors, events, origin/subframe |
| `assertTrustedSender`: main frame, exact origin | Runtime capability (remote `<origin>/*`, `forge-*`, `local: false`); per-command label and webview-origin check | `ipc_tests`: other origins, foreign window, navigated-away window |
| zod schemas in `bridge-contract.ts` | `contract.rs` | `contract::tests` (13); `ipc_tests::validates_input_before_any_native_effect` |
| `getRuntime` | `forge_get_runtime`: `macos`, package version, implemented capabilities only | `ipc_tests::reports_the_macos_runtime_and_only_implemented_capabilities` |
| `copyText` → `clipboard.writeText` | `tauri-plugin-clipboard-manager`, Rust side only (no JS permission) | `ipc_tests` validation and effect |
| `openExternal` → `shell.openExternal` (https/mailto) | `tauri-plugin-opener` `open_url` after validation | `ipc_tests`, `contract::tests` |
| `setUnreadCount` → `app.setBadgeCount` | `set_badge_count`, 0 clears (macOS badge is app-wide) | `ipc_tests` |
| `setThemeSource` → `nativeTheme.themeSource`, background repaint | `AppHandle::set_theme`; non-macOS background repaint on change and `ThemeChanged` | `window_state::tests`, `ipc_tests` |
| `showNotification`, click navigates | `mac-notification-sys` on a thread; click navigates the focused window; at most 32 click waiters | Validation in `ipc_tests`; click requires packaged acceptance |
| `openWindow`, multi-window | `WindowManager::create`, labels `forge-N`, creation order for focus fallback | `ipc_tests::opens_new_windows_on_canonical_routes` |
| Window chrome: hidden title bar, traffic lights (24, 17), sidebar vibrancy, 1280×800, min 720×520, dev-only devtools | `TitleBarStyle::Overlay`, `hidden_title`, `traffic_light_position`, `Effect::Sidebar` + follow window state, transparent (`macos-private-api`) | Constants; visual check pending packaged acceptance |
| Bounds/maximized persistence, `restoreVisibleBounds` | `WindowStateStore` JSON in the app config directory, atomic write; same visibility rule | `window_state::tests` |
| `will-navigate`, `setWindowOpenHandler`, `will-attach-webview` | `on_navigation`; `on_new_window` always denies native popups: same origin opens a Forge window, https/mailto open the browser. WKWebView has no `<webview>` tag | `navigation::tests` |
| Application menu (`menu.ts`) | `menu.rs`: predefined items for Electron roles; Forge items keep their ids and shortcuts; Window/Help registered with NSApp | `menu::tests`; `ipc_tests::sends_menu_commands_to_the_focused_window_only` |
| `forge://` deep links (`open-url`, argv, `second-instance`) | `RunEvent::Opened` and startup argv; queued before setup; `Info.plist` registers `forge` and `com.forge.desktop` | `navigation::tests`; `ipc_tests::navigates_deep_links_in_the_focused_window_or_queues_them` |
| `activate`, `window-all-closed` | `RunEvent::Reopen` → focus or create; `ExitRequested` without code is prevented on macOS | Packaged acceptance |
| `data-forge-host="macos"` on `dom-ready` | Bridge script sets it on `DOMContentLoaded` | `tauri-bridge-contract.test.ts` |
| `forge:host:event`: `broadcast`, `broadcastExcept`, `sendToFocused`, run sender | Tauri event emitted per window label | `ipc_tests`: sign-out broadcast, local-agent event routing; JS event test |
| Notification-only web permission handler | Not applicable: WKWebView web notifications are not granted; native notifications use the bridge | — |
| CSP header injected when missing (packaged) | Not portable to WKWebView for remote pages; the application origin must send its own CSP | Gap, 4e |
| `did-fail-load` retry dialog | Not ported: wry reports no main-frame load failure | Gap, 4e |
| Single-instance lock | LaunchServices keeps one instance of a bundled macOS app | — |
| Auth: `beginAuth`, `completeAuth`, `adoptAuthSession`, `signOut`, Better Auth events | Commands with validation; placeholder auth; `browser-auth` not advertised; sign-out broadcast | `ipc_tests`; implementation 4d |
| Local Codex runtimes | Commands with validation; events routed to the starting window; placeholder broker | `ipc_tests`; implementation 4d |
| Updater, `update-ready`, "Check for Updates…" | Menu item calls a no-op updater, like an unconfigured Electron build; `updates` not advertised | Implementation 4e |

Known behavior difference: wry asks the navigation hook about every frame, not
only the main frame. Inert `about:blank`/`about:srcdoc` frames and same-origin
`blob:` URLs stay allowed. A cross-origin `https` iframe (for example an agent
artifact preview on a storage origin) opens in the browser instead of loading
inline. Packaged acceptance in 4e must check previews.

What 4d needs: a `DesktopAuth` implementation. It must handle the PKCE request to
`/auth/desktop`, callbacks on `com.forge.desktop` (`.dev` for development)
through `RunEvent::Opened`, and binding the callback to the initiating window
label. It must also adopt cookies into WKWebView (`Webview::set_cookie`), restore
the session at startup, and keep offline sign-out working. Unbundled development
builds also need the `.dev` scheme registered. A `LocalRuntimes` implementation
must handle Codex discovery and supervision, using the existing sink and stopping
on `RunEvent::Exit`.

What 4e needs: bundle activation, signing and notarization, and an updater with
release metadata. Packaged acceptance must cover notification clicks, vibrancy,
deep links, load-failure handling, CSP and iframe previews.

Verification evidence, all at commit `544a51d`:

- `cargo test -p forge-desktop` passes 46 tests. Twelve of them drive the real
  generated ACL through the Tauri mock runtime: every command is denied from
  other, `http` and suffix origins, from foreign windows and from a window that
  navigated away. The JavaScript contract test passes 7 tests against the
  Electron preload. Renaming a bridge command fails the contract test, and
  widening the capability to `https://*` fails the scope test. Both mutations
  were reverted.
- Tauri release build, `FORGE_DESKTOP_APP_ORIGIN=https://app.forge.example bun
  run desktop:tauri:build`, built `target/release/Forge` (exit 0, 8m 12s). The
  binary contains the fixture origin and no development origin. `rust-objcopy`
  aborted while stripping debug info; this is a toolchain warning from the
  workspace `strip = "debuginfo"` setting, and the binary was still produced.
  With the origin unset or `http://`, a `custom-protocol` build fails. Nothing
  was bundled, launched, signed, notarized or published. Log:
  `.forge/rust-rewrite/milestone-4c-tauri-build.log`.
- Full gate, run with `node scripts/verify-rust-rewrite.mjs` and
  `LC_ALL=en_US.UTF-8` (Postgres refuses to start without a locale): source
  checks, formatting, Clippy, all 868 Rust tests and three typechecks passed.
  The reference step could not bind its fixed fixture ports because another
  crew session's gate held them. Log: `.forge/rust-rewrite/milestone-4c.log`
  (exit 1).
- The reference step rerun alone once the ports were free. Every assertion
  passed: 28 loop scheduler tests, 37 agent runtime tests, and 2,942 app tests,
  including the new contract test. Nine app UI tests timed out at the default
  5 seconds; 607 external-fixture tests remain skipped. Log:
  `.forge/rust-rewrite/milestone-4c-reference.log` (exit 1).
- The timeouts come from machine load (load average 45 to 60 from five
  concurrent crew gates), not from 4c, which changes no file under
  `apps/forge/src`. Each run failed a different set. Attempt 3 failed five
  other tests: three timeouts and two element queries that gave up waiting
  (`.forge/rust-rewrite/milestone-4c-attempt3.log`). An untouched checkout of
  the base commit `d303bed` failed two under the same load. Running the affected files alone timed out 21 of 50 tests, all
  timeouts (`.forge/rust-rewrite/milestone-4c-flaky-isolated.log`). Attempt 4
  also hit three Rust timing failures in `agents_http` and `loop_recovery`
  that passed in every other run (`.forge/rust-rewrite/milestone-4c-attempt4.log`).
  Timeouts and assertions were left unchanged. A clean full gate still needs a
  quiet machine.
- Earlier logs: `milestone-4c-initial.log` (Postgres refused to start without
  `LC_ALL`) and `milestone-4c-interrupted.log` (the `bun` wrapper received an
  external SIGTERM).
- Not run: packaged acceptance (4e), and the live browser sign-in and Codex
  runtime paths (4d).

### Integration gate

One integration branch merged the open rewrite PRs and ran a single full gate
on a quiet machine. The per-session gates had failed under shared load: five
sessions ran gates at once, JS tests hit 5-second timeouts, and fixed Postgres
ports collided.

Merged in order, each with a merge commit:

- #72 (3b14) at `628e45d`, which includes the reference Postgres lock and port
  wait;
- #75 (3b15) at `5a31e13`;
- #73 (4a) at `d94e829`;
- #76 (4c) at `e4124d3`;
- #74 (3b13b and the 3b close) at `4cee167`, then its later head `d6198ad`.

Conflicts:

- `docs/rust-rewrite.md`: every table row and milestone section from each side
  was kept. #74's added 3b13b paragraphs stay inside the 3b13b section, before
  3b14.
- `apps/forge/src/lib/recurring-issue-state.ts`: #72 binds the recurring save
  to the caller's `workspaceId`/`sessionId` and returns validation errors
  in-band; #73 wraps each call in `serverCall`. The merge keeps #72's handler as
  the Start implementation inside #73's adapter. The Rust endpoint already
  requires and checks the same two fields and returns the same `{ ok }` result.

Two fixes, each in its own commit:

- #72 added `loadSharedInbox` as a Start-only server function. It now goes
  through `serverCall` to `POST /api/workspace/inbox`, like 4a's other calls, as
  the 4a client mapping anticipated. One adapter test covers it.
- #73 added five files under `apps/forge/src/lib` without regenerating
  `rust/reference-inventory.json`, so the inventory check failed on #73 alone.
  The inventory is regenerated; no route or migration changed.

Gate: `bun run rewrite:verify` on `691966f` exited 0 in 14 minutes, with
`LC_ALL=en_US.UTF-8`, Python 3.12 and rustup's cargo 1.99.1. The 1-minute load
average was about 9 at the start, from no other gate. All 37 source-fixture
checks, rustfmt, Clippy and the three TypeScript checks passed. The Rust
workspace passed 950 tests with 0 failed and 0 ignored, including
`forge-desktop`'s 46. The `forge-agent-runtime` `DROP DATABASE` race seen
earlier under load did not occur. The reference step took the machine-wide
lock without waiting. JS: 3,064 app tests passed and 607 were skipped, plus 4
more app tests, 28 loop scheduler tests and 37 agent runtime tests. The skipped
tests are the existing environment-gated suites in 31 files. No test failed or
timed out. The 4c contract test (`tauri-bridge-contract.test.ts`, 7 tests)
passed. Log: `.forge/rust-rewrite/integration-gate.log` (exit 0).

Tauri release build, after the gate on the same commit:
`FORGE_DESKTOP_APP_ORIGIN=https://app.forge.example bun run desktop:tauri:build`
built `target/release/Forge` in 74 seconds (exit 0, no warnings). The binary
contains the fixture origin once and no development origin. Log:
`.forge/rust-rewrite/integration-tauri-build.log`. An earlier build without the
origin also exited 0 (`.forge/rust-rewrite/integration-tauri-build-no-origin.log`).
The origin is validated when the app starts (`resolve_app_origin`), not at
compile time, so that binary would refuse to start. Nothing was bundled,
launched, signed or published.

Not run: packaged acceptance (4e), live browser sign-in and Codex runtime paths
(4d), and the environment-gated external-fixture suites counted as skipped
above.

On this result, 3b13b, 3b, 3b14, 3b15, 4a and 4c are marked Passed.

Follow-up run on `cef9c38`, after merging #75's later head `146d38a`. That
commit makes `forge_store::agents::delivery::install` take its three foreign-key
locks up front with `NOWAIT` and a bounded retry, so it can no longer deadlock
(`40P01`) with agent writes. It changes only `forge-store` and the 3b15 section.
Rerun: rustfmt, Clippy and the full Rust workspace through
`scripts/test-rust-postgres.py`. 950 tests passed with 0 failed and 0 ignored,
including `forge-store`, `forge-server` and all 13 `agents_http` tests. Other
sessions' builds had resumed, and the load average was 26 to 30. Log:
`.forge/rust-rewrite/integration-followup-146d38a.log` (exit 0). Not rerun: the
source-fixture checks, the JS reference suites, the three TypeScript checks and
the Tauri build. The commit touches none of their inputs, so their results
above still stand.

### Milestone 4d

The Tauri host now signs in through the system browser, restores the session at
startup, and runs the local Codex CLI. Both sit behind the same `ForgeHost` /
`window.forgeDesktop` commands as 4c. The runtime now advertises `browser-auth`
and `local-agent-runtimes`, so the React UI uses the desktop sign-in and local
ChatGPT runs as it does under Electron.

- `src/auth` ports `desktop-auth.ts` and the `@better-auth/electron` main-process
  client. `begin` opens `/auth/desktop` with a 16-character state and a padded
  S256 challenge. A `com.forge.desktop://auth/callback#token=…` link (through
  `RunEvent::Opened`) or a pasted connection code is redeemed at
  `/api/auth/electron/token`. The request sends the stored cookies,
  `electron-origin: com.forge.desktop:/` and `x-skip-oauth-proxy`. The cookie jar
  keeps Electron's JSON format and Set-Cookie rules, including a zero `Max-Age`
  falling back to `Expires`. It is stored in the Keychain (`forge.cookie`, one
  generic-password service per bundle identifier) instead of `safeStorage`.
- `auth-ready` goes to the initiating window while it exists, otherwise to the
  focused one. `adopt` checks `/api/auth/get-session`, replaces only
  `better-auth.*` / `__Secure-better-auth.*` cookies in the WKWebView store
  (host-only, HttpOnly, SameSite=Lax), and returns `returnTo` only to the
  initiating window. Before the first window loads its route, the host restores
  the stored session into the cookie store, without network access. Sign-out
  clears the jar before the request, so it succeeds offline. Server errors are
  sent to the focused window as `auth-error`.
- The renderer and native requests use the user agent `… Forge-Desktop/<version>`.
  `host-platform.ts` uses it to recognize the desktop host before the bridge
  answers. The account sessions list shows it as "Forge Desktop".
- `src/codex` ports `model-broker`:
  - `discovery`: the same trusted locations and ownership/permission checks, and
    a minimal environment.
  - `process`: a JSON-lines child in its own process group. It stops with
    SIGTERM to the group, then SIGKILL after 2 s. Limits: 15 s requests,
    1,000,000-byte lines, 20 invalid lines.
  - `app_server`: read-only turns, user-reviewed approvals and the three Forge
    read tools.
  - `chatgpt`: the loopback OAuth/OIDC plan connection. The profile is in the
    Keychain; the registration and host id are 0600 files.
  - `broker`: one app-server for all runs. Events go only to the window that
    started the run. Approvals (5 min) and tool calls (60 s) have host-issued
    ids, belong to one run and are consumed on first use. Attachments are
    written as 0400 files in a 0700 `agent-runs/<runId>` directory.
  `RunEvent::Exit` stops the process group before the host exits.

Parity table:

| Electron behavior | Tauri implementation | Test |
| --- | --- | --- |
| `requestAuth`: state, padded verifier and challenge, `/auth/desktop` query order | `protocol::Transaction`, `authorization_url` | `desktop-auth-contract.test.ts` (Electron client); `auth::protocol::tests`; `auth::tests` |
| `authenticate`: `decodeURIComponent`, base64url payload, one-shot verifier, request body and headers | `BrowserAuth::authenticate`, `fetch` | Shared fixture `desktop-auth-contract.json` in both languages; `auth::tests` against a fake of the Rust 1d endpoints |
| `getSetCookie` / `getCookie` / `hasBetterAuthCookies` jar | `auth::cookies` | Shared fixture merges; `auth::cookies::tests` |
| `replaceRendererAuthCookies` on adopt, restore and sign-out | `RendererCookies` over `Webview::cookies` / `set_cookie` / `delete_cookie` | `auth::tests`; `ipc_tests` through the ACL |
| Initiating-window binding of `auth-ready` and `returnTo` | Pending window label; `HostWindows::has_window` | `auth::tests`; `ipc_tests::signs_in_adopts_and_signs_out_through_the_bridge` |
| Startup `restore`; offline `signOut` | `create_prepared` restores before the first load; jar cleared before the request | `auth::tests` restart and offline cases |
| Callback deep links | `RunEvent::Opened` → `handle_opened_url` | `ipc_tests::routes_authorization_callbacks_and_product_links_opened_by_macos` |
| CLI discovery and sanitized environment | `codex::discovery` | `codex::discovery::tests` |
| Process supervision, group kill, protocol limits | `codex::process` | `codex::tests` with a fake `codex` script: crash, oversized, invalid, silent, group cleanup |
| App-server requests, model list, plan token restart | `codex::app_server` | `codex::tests` |
| Broker: run binding, approvals, tool calls, cancel, abandoned tool calls, attachments | `codex::broker` | `codex::tests`; `ipc_tests::runs_codex_for_the_starting_window_and_stops_it_on_quit` |
| Event normalization | `codex::normalizer` | `codex::normalizer::tests` |
| ChatGPT plan OAuth | `codex::chatgpt` | Unit tests for registration, model parsing and token rules; the live flow is not run |

Differences from Electron:

- Intentional deviation from strict parity, decided by the user: the Tauri
  host accepts both callback links and the pasted connection code. Electron
  never handles `com.forge.desktop` callback links: `setupMain` is called with
  `csp: false` and no `scheme: true`, so `registerProtocolScheme` never runs,
  and only the pasted code completes sign-in. A callback link gets the same
  checks as a pasted code:
  - PKCE: the code is redeemed only with the S256 verifier the host generated
    for that request, and the server checks it against the challenge.
  - Single use: each `begin` clears earlier verifiers, and a verifier is
    removed on its first use. The server also consumes its ticket. A replayed
    or unsolicited callback finds no verifier and is rejected without a
    request.
  - Window binding: `auth-ready` and `returnTo` go only to the window that
    started the request.
  - Only the build's own scheme and the exact `auth/callback` path with a
    `#token=` fragment are accepted. A release build ignores `.dev` links.
- Unbundled development binaries cannot own a URL scheme on macOS. Development
  builds use the pasted connection code, as Electron development did. The `.dev`
  scheme needs a bundled build (4e).
- After a crash, the app-server is re-initialized when it restarts. Electron
  restarts the process without re-sending `initialize`.
- On quit, the host waits up to the 2 s grace period and then sends SIGKILL to
  the group. Electron's escalation timer is unref'd and does not run at exit.
- When no window is focused, auth errors from callback links go to the first
  window, as other focused-window events do in 4c.
- Not ported because nothing reads them: the `user-image://` proxy and the
  `get-session` local cache.

Verification ran with the integration branch merged at `691966f`. The commit sits
on `89bc313`, which since then only changes `forge-store` (not a `forge-desktop`
dependency) and the documentation. The full `rewrite:verify` gate was not run
here; it is left to the integration run.

- `cargo test -p forge-desktop`: 88 tests pass, 42 of them new: auth 18,
  Codex 20 and IPC 4. The new IPC tests use the real `BrowserAuth` and
  `CodexBroker` through the generated ACL. They cover sign-in with a pasted
  code, adoption and offline sign-out; callback links from `RunEvent::Opened`;
  and a Codex run that stays with its window, rejects another run's approval
  and stops its process group on quit. The suite passed twice in a row.
  Logs: `.forge/rust-rewrite/milestone-4d-tests-1.log` and `-2.log` (exit 0).
- The Codex tests run a fake `codex` shell script under `target/`. It starts a
  `sleep` helper the way the CLI starts its own helpers. No real account,
  ChatGPT or Codex CLI is used.
- `desktop-auth-contract.test.ts` runs Electron's `setupDesktopAuth` with the real
  `@better-auth/electron` client (5 tests). `vitest.config.ts` now inlines that
  package so `vi.mock("electron")` reaches it. The 19 Electron, host and
  session-display test files pass, 88 tests. Log:
  `.forge/rust-rewrite/milestone-4d-vitest.log` (exit 0).
- Mutation checks, both reverted. Changing one jar value in the shared fixture
  fails both the JavaScript and the Rust contract test. Signalling only the
  child instead of its process group fails both cleanup tests: the helper
  outlives quit.
- The 36 source-fixture `--check` steps of the gate pass, after regenerating
  `rust/reference-inventory.json` for the new Electron test file. Log:
  `milestone-4d-source-checks.log` (empty: no failures).
- `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --locked
  -- -D warnings` pass. Logs: `milestone-4d-fmt.log`, `milestone-4d-clippy.log`
  (exit 0). `bun run typecheck --force` passes 3 of 3 tasks
  (`milestone-4d-typecheck.log`, exit 0).
- Tauri release build, `FORGE_DESKTOP_APP_ORIGIN=https://app.forge.example bun
  run desktop:tauri:build`, built `target/release/Forge` (exit 0, 155 s). The
  binary contains the fixture origin and `Forge-Desktop/`, and no development
  origin. Log: `.forge/rust-rewrite/milestone-4d-tauri-build.log`. Nothing was
  bundled, launched, signed, notarized or published.
- Not run: the full gate, packaged acceptance (4e), a live browser sign-in
  against a deployed origin, the live ChatGPT plan OAuth flow, and a real Codex
  CLI.

### Milestone 4b implementation

This milestone delivers the existing React app as a standalone SPA against the
Rust server. Components, styles, the route tree, loaders and providers are
unchanged. The integration branch with PRs #72 to #76 (`32f8d77`) is merged in.
Every client call from #72 (the shared inbox, the three recurring-issue calls
and shared cycles) goes through `serverCall`.

Separating the SPA from TanStack Start:

- Every `createServerFn`, `createServerOnlyFn` and server-only helper from the
  39 client modules moved into a `*.start.ts` companion beside its module. The
  companion registers the Start implementation with `provideStart`. The module
  keeps the exported call, built with `serverCall<typeof Start.XOnStart>(rust)`.
  It imports the companion as a type only.
- Only the Start router (`src/router.tsx`) imports the companions, through
  `src/lib/server-transport/start-functions.ts`. The Start app and its
  reference tests behave as before. A call with no registered Start
  implementation rejects instead of throwing synchronously.
- `importCanonicalProjectState` exists only in its Start companion. It has no UI
  caller, and project import goes through the Rust imports endpoints. The
  decision is recorded in `docs/rust-rewrite-client-mapping.md`.
- Router options and the session hooks moved to `src/app-router.ts`, shared by
  both routers. The root route's providers moved into an exported `AppFrame`,
  which the SPA uses as the root shell in place of the Start HTML document.

The SPA build:

- `apps/forge/spa/` holds `index.html`, `main.tsx` and its own generated route
  tree. `vite.spa.config.ts` builds it to `dist/spa` with the transport fixed to
  Rust and the `src/routes/api` files ignored. `bun run dev:spa` proxies `/api`
  (including WebSockets) to `FORGE_RUST_BIND`.
- `spa/server-boundary.ts` fails the build if Start, Nitro, workflow, database,
  provider SDK, Better Auth server code, a `.start`/`.server` module or the
  Start router enters the graph. The gate now runs `build:spa`.

Rust:

- `POST /api/auth/change-email` follows Better Auth 1.6.26 as Forge configures
  it. The link goes to the new address, and the account moves only when that
  link is opened. `verify-email` completes the confirmation and verification
  steps, signing in a signed-out browser. It has Better Auth's throttle of 3
  requests per 10 seconds.
- `FORGE_SPA_ORIGINS` adds trusted origins for writes and auth callbacks.
- `FORGE_SPA_DIR` serves a built SPA from the Rust origin. Page paths fall back
  to `index.html`, `/assets/` files are immutable, and `/api` paths, missing
  assets and path escapes are 404.
- `scripts/test-rust-postgres.py` passes extra arguments through to
  `cargo test`, for narrowed local reruns. The gate passes none.

`scripts/spa-local-stack.mjs up|down` runs a disposable loopback PostgreSQL,
the Rust server with the fixture agent runtime and local files, and the Vite
SPA. `up --built` serves `dist/spa` from Rust instead. It seeds two verified
accounts, because the stack has no mail provider. A placeholder managed OpenAI
model (as in the Rust agent tests) lets Auto route to the fixture runtime; no
runtime in the stack calls a provider.

Tests:

- Rust: change-email HTTP acceptance (refusals, throttle, existing address,
  confirmation, verification, signed-out sign-in), SPA origin acceptance, the
  change-email token against the installed Better Auth (`crypto.changeEmailJwt`
  fixture), and SPA serving unit tests.
- React: transport registry tests, server-boundary tests, and a regression test
  for each client bug below.

Browser acceptance (`carbon browser`, against `scripts/spa-local-stack.mjs`):

- **Vite dev server** proxying to the Rust debug build, recorded in
  `.forge/rust-rewrite/milestone-4b-browser.mp4`:
  - Sign in as a seeded account, then create a workspace with an uploaded logo.
  - Send a Forge agent message with an attached `notes.txt`. Rust stored the
    file under its local storage, and the fixture runtime streamed its reply.
  - Open `/settings/profile` directly and reload it.
  - Create a second workspace and switch back.
  - In a second tab, switch workspace, then sign out. The first tab followed
    each change without a focus event and landed on
    `/login?redirect=%2Finbox`. Signing in as the other account there moved
    both tabs to onboarding.
- **Built SPA served by Rust** (`up --built`):
  - A signed-out deep link redirects to `/login?redirect=…`. Sign-in returns
    to it, and a reload keeps the page.
  - `/join/<dotted token>` gets `index.html` with `no-cache`, hashed
    `/assets/*` files are immutable, and a missing asset or unknown `/api` path
    is 404.
  - A sign-out in one tab sent a hidden second tab to sign-in, and signing in
    again moved it back into the app.
- Change-email was not exercised in the browser, because the local stack has no
  mail provider. The Rust HTTP test covers the whole link flow.

Acceptance found two client bugs, shared with the Start app, and both are fixed:

- `changesPreferenceIdentity` only matched string URLs, but Better Fetch passes
  its hooks a `URL` object in the browser. Sign-in, sign-out and workspace
  switches therefore never settled the protected session. A tab re-verified only
  on its 30-second poll or a window focus, so the page stayed on "Verifying
  your session…" for up to 30 seconds after sign-in.
- After a sign-out in another tab, the identity provider compared `null`
  (unknown) with `null` (signed out) and skipped the route reset, so that tab
  never reached sign-in. Unknown is now `undefined`.

Unoptimized scrypt took about 20 seconds per sign-in in dev builds, so
`Cargo.toml` now optimizes `scrypt`, `salsa20`, `pbkdf2` and `sha2` in the dev
profile, as it already did for `num-bigint-dig`.

Gate evidence:

- `bun run rewrite:verify` exited 0. Log: `.forge/rust-rewrite/milestone-4b.log`.
  - all 37 source reference checks;
  - rustfmt and Clippy;
  - the Rust workspace on disposable PostgreSQL: 955 passed, 0 failed;
  - reference suites: app 3,090 passed and 607 skipped (the existing
    environment-gated suites), workflow 4 passed, agent runtime 37 passed, loop
    scheduler 28 passed;
  - typecheck in all three packages;
  - `build:spa`, with no server-only module in the graph.
- The first run (`.forge/rust-rewrite/milestone-4b-run1.log`) exited 1. Every
  other step passed, but the Rust test step crashed before running any tests:
  the merge had kept this branch's `run_sql` call, and the integration branch had
  replaced that helper with a file-fed `subprocess.run`. Using the integration
  branch's call fixed it.
- Nothing was skipped. Change-email was not exercised in the browser (see
  above).

### Milestone 4e1 implementation

This milestone ports the server half of 4e. The branch merges #72's branch
first, so it carries #72's production migration-receipt preflight. Packaging,
signing, the `forge-desktop` updater plugin and packaged acceptance belong to
4e2, after 4d.

Ported routes (`forge-server::desktop_releases`, store in
`forge_store::desktop_releases`, contract in `forge_core::desktop_releases`):

- `POST /api/internal/desktop/releases` registers immutable artifacts on a
  draft release.
- `POST /api/internal/desktop/releases/{version}/promote` promotes a complete
  draft, paused or superseded release and supersedes the current one.
- `POST /api/internal/desktop/releases/{version}/pause` pauses the promoted
  release. No earlier release is restored; the operator script promotes
  `FORGE_DESKTOP_FALLBACK_VERSION` explicitly, as before.
- `GET /api/desktop/updates/darwin/{arch}` is the Squirrel.Mac feed for
  Electron clients. Its responses are unchanged: 404
  `{"error":"Unsupported architecture."}`, 204 with no release, or 200
  `{url,name,notes,pub_date}` with `cache-control: no-store`.
- `GET /api/desktop/updates/tauri/darwin/{arch}/{current_version}` is the new
  Tauri feed (see below).

The operator routes keep the source's bearer check on
`FORGE_DESKTOP_RELEASE_API_SECRET` (trimmed, compared by digest), the 401
`{"error":"Unauthorized."}` body and the 400 `{"error": message}` envelope
with the source's messages. The promoted-release read
(`GET /api/desktop/releases/promoted`) stays with #73 (4a) in
`bootstrap::promoted_release`. The feeds use
`forge_store::desktop_releases::promoted`, which returns the same public
shape without updater signatures. This branch does not register the path a
second time, so axum has no duplicate route.

Production promotion preflight: when `VERCEL_ENV=production`, promote first
checks that the database's migration receipts match the source manifest, using
#72's `schema_readiness`. If they do not, it returns 400 with #72's `BLOCKED`
message and changes nothing. Pause never waits on the preflight because it is
the emergency stop. The build-time `forge-production-schema` binary from #72
is unchanged.

Deliberate deviations:

- Validation failures return fixed messages (`The desktop release request is
  invalid.`, `Use a semantic version without a v prefix.`) instead of Zod's
  JSON issue dump. Status codes are unchanged. The release script only reads
  the status.
- Registration runs in one transaction. The source could leave a draft row or
  some artifacts behind when a later step failed. Registration, promotion and
  pause also take one advisory lock, so concurrent promotions serialize instead
  of failing on the one-promoted index.
- Database errors return 400 `Desktop release request failed.` on operator
  routes and a bare 500 on feeds, without driver messages.
- A registration may carry up to six artifacts instead of four, to add the two
  Tauri bundles.

#### Tauri updater artifact and release metadata

Decision: each release adds one Tauri updater bundle per architecture, next to
the Electron dmg and zip. The bundle is `Forge-{version}-{arch}.app.tar.gz`
under the existing `desktop/v{version}/darwin/{arch}/` prefix, registered with
`kind: "tar.gz"` and `signature`. The signature is the contents of Tauri's
minisign `.sig` file. The server checks its shape and never verifies it; the
app's embedded updater public key does.

Schema: `0081_desktop_updater_artifacts.sql` (0080 until milestone 5's main
merge) is an expand-only migration. It
widens `desktop_release_artifacts_kind_check` to `tar.gz` and adds a nullable
`updater_signature`. A check constraint allows the signature on `tar.gz` rows
only and requires it there. Drizzle's `schema.ts`, snapshot, journal and
`migrations.generated.json` are updated, and `drizzle-kit generate` reports no
drift. Keeping bundles in the same table means the 3b7 desktop retention
cleanup and the unique `object_key` cover them without changes. The
TypeScript reference reads and writes are unaffected. Because the manifest now
includes this migration, the production preflight blocks promotion until it
is applied.

Rewrite-branch migrations must be renumbered after main's on each main merge.
They are currently `0080_agent_auto_connection_preference.sql` and
`0081_desktop_updater_artifacts.sql`, after main's
`0079_immutable_identity_coverage.sql`. Each renumbering also updates its
snapshot, journal entry (with a `when` later than main's last),
`migrations.generated.json` and the reference inventory.

Promotion rules: the source's four artifacts stay required. A release that
carries any `tar.gz` must carry both, or promotion fails with
`Desktop release is missing {arch}:tar.gz.`. Electron-era releases without
bundles stay promotable; Tauri clients get 204 for them.

Tauri feed: Tauri's `{{arch}}` values `aarch64` and `x86_64` map to `arm64` and
`x64`; anything else returns 404 `Unsupported architecture.`. A
`current_version` that is not `x.y.z` returns 400. The feed returns 204 with no
promoted release, no bundle for the architecture, or when the client already
runs the promoted version. Otherwise it returns 200
`{version,notes,pub_date,url,signature}` with `cache-control: no-store`,
Tauri's dynamic-server format. Any promoted version other than the client's is
offered, so pause plus a fallback promotion rolls Tauri clients back just as
Squirrel rolls back Electron clients. 4e2 must configure the updater with
endpoint
`{app origin}/api/desktop/updates/tauri/darwin/{{arch}}/{{current_version}}`,
the minisign public key, and a version comparator that accepts any version
other than the current one. The default comparator refuses downgrades.

Electron compatibility and migration path:

1. Ship 0080 and the Rust routes. The Electron feed and the existing
   operator script keep working unchanged.
2. The bridge release is the first Tauri build. Its Squirrel `zip` contains
   the Tauri `Forge.app` with the same bundle identifier and Developer ID team
   as the Electron app, so Squirrel.Mac's code-signing requirement accepts it.
   It also registers both `tar.gz` bundles. Electron clients update through
   the zip and come back as Tauri clients on the Tauri feed.
3. Later releases keep publishing the zip for as long as Electron clients
   remain in the field, so stragglers still reach the latest Tauri build.
   Dropping the zip would need the source's four-artifact rule relaxed; that
   is a separate decision.
4. 4e2 extends `prepare-candidate.ts`, `upload-candidate.ts` and
   `change-release-state.ts`. The public `manifest.json` and per-architecture
   `SHA256SUMS` list the `tar.gz` artifacts too, with `signature` in the
   manifest. The promote check also verifies the Tauri feed's `version` and
   `url`.

Signing keys, notarization, publication and real promotion are not part of
this work.

Tests: `forge-core` has 7 contract unit tests: strict fields and bounds,
malformed metadata (mirrors the reference test), signature shape, promotion
completeness, public URL rules and architecture mapping. `forge-store` has 1
ISO timestamp test. `forge-server/tests/desktop_releases.rs` has 3 HTTP tests
without a database. They cover the bearer boundary (mirrors the reference
test), validation and feed architecture checks. It also has 1 Postgres test in
an isolated `forge_rust_desktop_releases` database, added to
`scripts/test-rust-postgres.py`. That test covers registration idempotency and
immutability, atomic failure, promotion completeness, both feeds and their
headers, the Electron-to-Tauri bridge release, pause, rollback, the signature
constraint, concurrent promotion and the production preflight with and
without the full receipt set. The reference `desktop-release-contract.test.ts`,
`schema-migrations.test.ts` and `production-schema.test.ts` pass against the
new migration (3 files, 11 tests).

Checks on this branch after merging the integration branch (`32f8d77`, gate
passed on `691966f`). All ran on a quiet machine and exited 0:

- `cargo fmt --all -- --check`
  (`.forge/rust-rewrite/milestone-4e1-fmt.log`)
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
  (`.forge/rust-rewrite/milestone-4e1-clippy.log`)
- The 12 new Rust tests, run on a disposable loopback PostgreSQL built the same
  way as `scripts/test-rust-postgres.py`: forge-core 7 passed, forge-store 1
  passed, forge-server 4 passed, 0 failed
  (`.forge/rust-rewrite/milestone-4e1-tests.log`)
- `bun run typecheck --force`: 3 of 3 packages passed
  (`.forge/rust-rewrite/milestone-4e1-typecheck.log`)
- The reference inventory check and the 3 reference test files above: 11
  passed (`.forge/rust-rewrite/milestone-4e1-vitest.log`)

The full `bun run rewrite:verify` was not run here. At the orchestrator's
request, it belongs to the next integration run.

### Milestone 4e

The Tauri host is now a bundled macOS app with a working updater, and the
release scripts handle its artifacts. Packaged checks ran against a local HTTPS
origin in front of the Rust server. They did not touch production, real
provider accounts, or real signing keys.

Packaging (`tauri.conf.json`, `Entitlements.plist`):

- `Forge.app` and a DMG. The bundle uses `com.forge.desktop`, the version from
  `apps/forge/package.json`, the Productivity category, the existing icons,
  the URL schemes `forge` and `com.forge.desktop`, and Electron's ATS keys. It
  needs macOS 12 or later and uses the hardened runtime. The entitlements file
  is empty because WKWebView needs no JIT exception.
- `bun run desktop:tauri:bundle` (`scripts/desktop-tauri-bundle.mjs`) builds it.
  Like `desktop:make`, it requires `FORGE_DESKTOP_APP_ORIGIN`. It stamps the
  build year into the copyright, as `forge.config.ts` does. With
  `FORGE_DESKTOP_UPDATE_BASE_URL`, it also requires
  `FORGE_DESKTOP_UPDATER_PUBKEY` and `TAURI_SIGNING_PRIVATE_KEY`, and it writes
  a signed `Forge.app.tar.gz`. Without those settings, the build has no update
  checks and no updater bundle, like an Electron build without an update
  service. With no `APPLE_*` variables set, the app is signed ad hoc.
- `build.rs` refuses a release build that has only one of the two updater
  settings, has a non-https base URL, or has a malformed minisign key.

Updater (`src/updater.rs`):

- The updater uses `tauri-plugin-updater` against the 4e1 feed
  `{base}/tauri/darwin/{{arch}}/{{current_version}}`, with the compiled-in
  public key and the desktop user agent. `allowDowngrades` accepts any version
  other than the current one, so pause plus a fallback rolls clients back.
  `requireSignedVersion` rejects a signature whose trusted comment names
  another version.
- The first check runs 30 s after launch, then every 6 h, and "Check for
  Updates…" runs one immediately. Overlapping checks are coalesced. A version
  that is already installed is not downloaded again.
- After an install, every window gets `update-ready`. Then a native dialog,
  "Forge {version} is ready to install.", offers Restart or Later. Restart goes
  through `request_restart`, so the exit handlers stop Codex first. `updates`
  is advertised only when the build has updater settings.

4c deferrals:

- CSP: when the user agent carries ` Forge-Desktop/`, the Rust server adds
  Electron's packaged CSP to HTML responses that have none
  (`forge-server/src/desktop_document_policy.rs`). It also sets
  `vary: user-agent`. A test parses the policy string from
  `electron/main/security.ts`, so the two cannot drift apart.
- Cross-origin iframe previews: Electron's CSP has no `frame-src`, so
  `default-src 'self'` blocks them before wry's navigation hook runs. Both hosts
  behave the same: no request and no browser window. Same-origin previews load
  inline.
- Deep links, notification click and vibrancy: unchanged from 4c. Results are
  below.
- `did-fail-load` retry dialog (`src/load_failure.rs`): wry's WebKit
  navigation delegate does not implement
  `webView:didFailProvisionalNavigation:withError:` or
  `webView:didFailNavigation:withError:`.
  - At the first window, the host adds both methods to the class of the
    webview's live delegate. It takes the class from the delegate object
    because objc2 registers wry's class under a generated, version-specific
    name. It then sets the delegate again, because WebKit records a
    delegate's optional methods when the delegate is set.
  - A watched window starts on `about:blank` and loads its route only after the
    observer is attached, so a failed first page is also reported.
  - WebKit sends these callbacks for the main frame only. Electron ignores
    `ERR_ABORTED`; WebKit's equivalents are ignored here:
    `NSURLErrorCancelled`, and the policy and plug-in interruptions (102, 204)
    caused by Forge's own navigation decisions.
  - Other failures show Electron's warning: "Forge couldn’t reach the
    application server.", with the error description underneath, and the
    buttons Retry and Close Window. The warning is a sheet on the failing
    window, as with Electron's `showMessageBox(window, …)`. Retry loads the
    failing URL again (`NSErrorFailingURLKey`) when it is on the application
    origin, and otherwise reloads. Each reported failure is also logged to
    stderr.
  - Differences from Electron: a window gets at most one prompt at a time
    instead of stacked boxes. Electron's dialog `title` is not shown on macOS,
    so it is dropped.
  - Unit tests cover the ignored codes, the retry target, both answers,
    windows that closed before or during the prompt, and one prompt per
    window.
  - The round 2 integration gate ran these 6 tests at `1f40c17`. Packaged
    runs then found two bugs, both now fixed: a hardcoded class name, and a
    missing failing URL. After the fixes, `cargo clippy -p forge-desktop
    --all-targets -- -D warnings` passes and `cargo test -p forge-desktop`
    passes 102 tests (`.forge/rust-rewrite/milestone-4e-load-failure-checks.log`).
  - Packaged check (`.forge/rust-rewrite/milestone-4e-load-failure.log`). The
    HTTPS front was stopped while the Rust server kept running:
    - a warm `forge://inbox/load-failure` was reported as `NSURLErrorDomain
      -1004`;
    - a second link while the warning was open logged the failure but did not
      add a second prompt;
    - a cold start of the fixed build reported
      `https://localhost:47443/` as the failing URL.
  - Quitting through an Apple Event is refused (`-128`) while the sheet is
    open, as AppKit does for any sheet.
  - Not yet checked: the warning's appearance and its Retry and Close Window
    buttons. Those need Screen Recording and Accessibility.

Release scripts: `prepare-candidate.ts --host tauri [--bundle-dir]` takes the
Tauri bundle. It zips `Forge.app` with `ditto` for Squirrel and adds
`Forge-{v}-{arch}.app.tar.gz` with its `.sig` as `signature`.
`upload-candidate.ts` and `change-release-state.ts` accept the four Electron
artifacts plus either zero or two `tar.gz` artifacts, and the manifest
requires a signature on each `tar.gz`. Promotion now also checks the Tauri feed
for each architecture against the manifest's version, url and signature.
`--host electron` is still the default.

Packaged acceptance harness (`rust/crates/forge-desktop/acceptance/`, see its
README):

- a disposable PostgreSQL with the reference migrations and one seeded
  password account;
- the debug `forge-server`;
- a Bun TLS front at `https://localhost:47443` that proxies `/api/*` to Rust
  and serves fixture pages that stand in for the React UI;
- a fake R2 bucket and download origin at `https://localhost:47444`.

The TLS certificate comes from a throwaway local CA, trusted in the login
keychain only for the run. The updater key is a throwaway with a password.
Both live in `~/.forge-4e-acceptance-secrets`, outside the repository.
`release.sh` runs the real upload, promote and pause scripts. A Bun preload
replaces only their environment validation, which rejects loopback origins by
design.

Packaged results, on this Mac (Darwin 25.6, arm64) with ad hoc signed 0.1.0
and 0.1.1 bundles installed in `.forge/rust-rewrite/4e-acceptance/install`.
Evidence is in `.forge/rust-rewrite/`. Every request the app made is in
`4e-acceptance/env/requests.jsonl`.

| Check | How | Result | Evidence |
| --- | --- | --- | --- |
| Bundle metadata | `Info.plist`, `codesign -dv`, `.sig` trusted comment | Pass: identifier, version, schemes, ATS, category, hardened runtime, `version:` in the signature | `milestone-4e-bundle-0.1.0.log`, `milestone-4e-bundle-0.1.1.log` |
| Release flow with Tauri artifacts | `prepare-candidate --host tauri`, `release.sh upload/promote/pause` | Pass: 18 objects, manifest, checksums, Squirrel and Tauri feeds verified on promote | `milestone-4e-release-scripts.log`, `milestone-4e-update-scenarios.log` |
| Desktop CSP and user agent in WKWebView | `GET /` from the app | Pass: `Forge-Desktop/` user agent, Electron CSP on the document | `requests.jsonl` |
| Update not offered | 0.1.0 promoted, client 0.1.0 | Pass: 204 | `milestone-4e-update-scenarios.log` |
| Update paused | 0.1.1 promoted then paused without fallback, client 0.1.0 | Pass: 204 | same |
| Update offered and applied | 0.1.1 promoted again, client 0.1.0 | Pass: 200, `tar.gz` downloaded, signature accepted, bundle replaced with a valid 0.1.1 signature. After relaunch the app reports 0.1.1 and gets 204 | same |
| Rollback | 0.1.1 paused with fallback 0.1.0, client 0.1.1 | Pass: 0.1.0 offered and installed. After relaunch the app reports 0.1.0 and gets 204 | same |
| Deep links | `open -a <install>/Forge.app <link>` warm and cold | Pass: `forge://inbox/deeplink-warm?x=1#h` and cold `forge://inbox/deeplink-cold?y=2#frag` load the route. `forge://evil/../x`, encoded traversal, non-callback `com.forge.desktop://` links and an unsolicited auth callback are ignored | `milestone-4e-deep-links.log` |
| Cross-origin preview iframe | fixture iframe to `https://localhost:47444/preview.html` | Pass: no request, no browser window. Same-origin preview loaded | `requests.jsonl` |

Not done here. The session could not get Screen Recording or Accessibility
permission, so nothing could be clicked or captured. These checks are skips,
not passes:

- browser sign-in through the callback link, and through a pasted connection
  code;
- restart recovery of the signed-in session;
- notification click;
- the vibrancy screenshot;
- iframe visuals;
- local Codex cleanup on Cmd+Q;
- the Restart and Later buttons in the update dialog (the install itself was
  verified, and relaunches were done by quitting through an Apple Event);
- screenshots and screen recordings.

React UI in WKWebView, non-interactive part. The checks above used the
fixture page. 4b (#80) is now merged into this branch. With
`FORGE_ACCEPTANCE_UI=react`, the harness has the Rust server serve
`apps/forge/dist/spa` (`bun run build:spa`) through `FORGE_SPA_DIR`, and the
HTTPS front forwards every path to it, WebSocket upgrades included. A rebuilt
0.1.0 bundle (`Copyright © 2026 Forge`) was launched against it. Results, from
`4e-acceptance/env/requests.jsonl`:

- `/inbox` and `/` came back as the React `index.html` with the desktop CSP
  and `vary: user-agent`.
- WKWebView loaded every module script, the stylesheets and the Geist font
  with 200s.
- The app called `/api/workspace/auth-state` and `/api/auth/get-session`,
  then loaded the sign-in route's chunks, including
  `desktop-auth-capability`. So the React UI recognized the desktop host and
  routed a signed-out session to sign-in.
- One 404, `/img/Logo%20Forge.png`, was a 4b bug, not a desktop one:
  `forge-server/src/spa.rs` looked files up by the raw request path. It now
  percent-decodes each segment before the lookup. A segment that decodes to
  `/`, `\`, NUL, `.`, `..` or invalid UTF-8 refuses the path, and the
  component and canonical-root checks run on the decoded form. The tests cover
  the logo, `%2e%2e` in both cases, encoded slashes and backslashes, NUL and
  invalid UTF-8. Against the live server, the logo now returns 200
  `image/png`, and `%2e%2e` paths sent directly to Rust return 404 or the
  index fallback, never a file outside the build
  (`.forge/rust-rewrite/milestone-4e-spa-decoding.log`).

Not yet checked: how the React UI looks and behaves in the window. That needs
screenshots and input.

Workarounds in the harness only:

- Bun 1.3.5's AWS SDK path rejects the local leaf certificate
  (`ERR_TLS_CERT_ALTNAME_INVALID`), while curl, Bun `fetch` and `node:https`
  accept it. TLS verification is off for the loopback upload process only.
- `stage-release.ts` adds x64 placeholders, because this Mac builds arm64 only
  and a release needs both architectures.
- The first DMG build left a copy of `Forge.app` in `/Applications`. That
  copy was removed and unregistered. The three later bundle runs did not
  repeat it, so its cause is unconfirmed.

Left for a real release. Each item needs separate authorization:

1. A Developer ID Application identity (`APPLE_SIGNING_IDENTITY`) with the same
   team as the Electron app. The bridge release depends on it, because
   Squirrel.Mac accepts the Tauri app only under the same designated
   requirement.
2. Notarization. Tauri reads `APPLE_ID`, `APPLE_PASSWORD` and `APPLE_TEAM_ID`,
   or an App Store Connect API key. CI exports `APPLE_APP_SPECIFIC_PASSWORD`
   for Electron.
3. A production updater keypair. The private key and its password become CI
   secrets, and the public key goes into `FORGE_DESKTOP_UPDATER_PUBKEY`.
   `FORGE_DESKTOP_UPDATE_BASE_URL` is the production
   `/api/desktop/updates`.
4. CI changes: an x64 build, `desktop:tauri:bundle` instead of
   `desktop:make`, and `prepare-candidate --host tauri`.
5. Publishing to the real bucket and promotion through the existing operator
   flow and pause policy.

Checks on this branch after merging 4d (#79) and 4e1 (#78). All exited 0:

- `cargo fmt --all --check` and
  `cargo clippy --workspace --all-targets --locked -- -D warnings`
  (`.forge/rust-rewrite/milestone-4e-clippy.log`)
- `cargo test -p forge-desktop --locked`: 96 passed
  (`.forge/rust-rewrite/milestone-4e-desktop-tests.log`)
- `scripts/test-rust-postgres.py` (the whole workspace, including forge-server
  and the 4 new `desktop_document_policy` tests): 1,016 passed, 0 failed, 0
  ignored (`.forge/rust-rewrite/milestone-4e-rust-postgres-tests.log`)
- `bun run typecheck --force`: 3 of 3 packages
  (`.forge/rust-rewrite/milestone-4e-typecheck.log`)
- `node scripts/rust-rewrite-inventory.mjs --check`
  (`.forge/rust-rewrite/milestone-4e-inventory.log`)
- `FORGE_DESKTOP_APP_ORIGIN=https://app.forge.example bun run desktop:tauri:build`
  (`.forge/rust-rewrite/milestone-4e-tauri-build.log`)
- `bun run desktop:tauri:bundle -- --target aarch64-apple-darwin` with the
  acceptance settings, for 0.1.0 and 0.1.1 (the bundle logs above)

The full `bun run rewrite:verify` was not run here. It belongs to the next
integration run.

### Integration gate 2

A second integration branch, started from `a0073bd` (#77 merged), merged in
order, each with a merge commit:

- #78 (4e1) at `bb89529`;
- #79 (4d) at `bd92197`;
- #80 (4b) at `42aaedf`;
- #81 (4e) at `85b1ca3`, then its later head `1f40c17`. #81 already contained
  #78 and #79, and its later head also merges #80 and adds the load-failure
  retry dialog.

Conflicts:

- `docs/rust-rewrite.md`: every table row and milestone section was kept, each
  row with the newest status from its own PR. #81 moves the 4e1 section after
  4d; the two copies were identical, and only one remains. #80 arrived twice,
  directly and through #81, which left two identical 4b sections. One was
  removed in a separate commit.
- `rust/crates/forge-server/src/state.rs`: #78 adds `desktop_releases` and #80
  adds `spa` to `AppState`. Both fields are kept, and both start as `None`.
- `scripts/test-rust-postgres.py`: #78 adds
  `FORGE_RUST_DESKTOP_RELEASES_TEST_DATABASE_URL`, and #80 passes extra
  arguments through to `cargo test`. Both are kept; the gate passes no extra
  arguments.
- `rust/reference-inventory.json` merged without a conflict, and its check
  passes.

No merge changed code behavior. #81's `desktop_document_policy` layer now also
wraps #80's SPA fallback, as 4e intends: React documents served by Rust get the
desktop CSP for the `Forge-Desktop/` user agent when they have none. #80's
fallback never serves `/api/*`, so #78's desktop release routes are unaffected.

A first full gate on `8fb55dc` (#78 to #80, before #81) started at a load of 7.
Another session's build then raised the load to about 44, and the gate exited
1. Rust passed 1,009 of 1,009. One JS test failed:
`recurring-issue-settings.test.tsx` gave up waiting about 1 second for its
menu item. No merged PR changes that file. It passed 5 of 5 times when run
alone right afterwards, at a load of 40. Log:
`.forge/rust-rewrite/integration2-gate-load.log` (exit 1). A rerun was stopped
during its Rust step to add #81; its Postgres fixture shut down cleanly
(`.forge/rust-rewrite/integration2-gate-aborted-for-81.log`).

Gate: `bun run rewrite:verify` on `dc05fe5` exited 0 in 11 minutes, with
`LC_ALL=en_US.UTF-8`, Python 3.12 and rustup's cargo 1.99.1. The 1-minute load
average was 8.5 at the start. All 37 source-fixture checks, rustfmt, Clippy and
the three TypeScript checks passed. The Rust workspace passed 1,027 tests with
0 failed and 0 ignored, including `forge-desktop`'s 102 (6 of them
`load_failure`). The reference step waited briefly for fixed ports held by
another run, then ran. JS: 3,096 app tests passed and 607 were skipped, plus 4
more app tests, 28 loop scheduler tests and 37 agent runtime tests. The skipped
tests are the existing environment-gated suites in 31 files. No test failed or
timed out, `recurring-issue-settings.test.tsx` included. The desktop contract
tests passed: `tauri-bridge-contract` 7 of 7 and `desktop-auth-contract` 5 of
5. Log: `.forge/rust-rewrite/integration2-gate.log` (exit 0).

Tauri release build on the same commit:
`FORGE_DESKTOP_APP_ORIGIN=https://app.forge.example bun run desktop:tauri:build`
built `target/release/Forge` in 44 seconds (exit 0, no warnings). The binary
contains the fixture origin once and no development origin. Log:
`.forge/rust-rewrite/integration2-tauri-build.log`. The same build on `8fb55dc`
also exited 0 (`.forge/rust-rewrite/integration2-tauri-build-8fb55dc.log`).

Not covered by this gate: `desktop:tauri:bundle`, packaged acceptance, and the
checks that 4d and 4e list as not run or skipped. Those include live browser
sign-in, restart recovery, the ChatGPT plan OAuth flow, a real Codex runtime,
notification clicks, update-dialog buttons and screenshots. They stay skips. On
this result, 4b, 4d and 4e1 are marked Passed, and 4e is marked Passed for the
gate with those packaged checks still listed as skipped.

### Milestone 5

Work in progress. This section grows as each part lands.

#### Environment-gated reference suites

Every gate so far has skipped 607 JS tests in 31 files. Each file was run on
its own to count them (`vitest run <file>`, no fixture variables set):

| Group | Files | Tests | What they need |
| --- | --- | --- | --- |
| Neon staging branch, URL variables | `member-capacity` 17, `subscription-reconciliation` 62, `usage-ledger` 23, `workspace-trial` 12, `team-capacity` 23, `team-visibility` 6, `serialized-migrations` 3, `integration-fixtures` 1, `database-release-rehearsal` 2 | 149 | A `postgresql://` URL that passes `assertMigrationTarget` or `assertIsolatedTestConnection` |
| Neon staging branch, credential files | `commands` 24, `documents` 20, `imports` 43, `definitions` 19, `issues` 147, `loops` 41, `monitor` 6, `initiatives` 7, `projects` 17, `preferences` 12, `profiles` 10, `resource-authorization` 13, `team-resources` 13, `template-application` 11, `saved-views` 14, `tenant-integrity` 21, `uploads` 19, `file-delivery` 7 | 444 | A JSON credential file whose URL passes the same guards for one of the staging-derived targets in `database-targets.ts` |
| Live staging providers | `staging-providers.integration` 4, `vercel-artifact-blob-store.integration` 1, `private-files.acceptance` 7 | 12 | Staging provider credentials (below) |
| Local browser | `file-preview.browser` 2 | 2 | `FORGE_FILE_BROWSER_TESTS=1` and Playwright's Chromium and Firefox |

The 593 database tests are not just waiting for a local URL. Their guards
accept only the registered Neon staging branch: the exact direct host
(`ep-blue-shadow-zauhwkjz.c-2.eu-west-2.aws.neon.tech`), port 5432,
`sslmode=require` or `verify-full`, the expected database name, and a
`neon.branch_id` setting equal to `br-autumn-union-za0opf1e`. They connect
through `@neondatabase/serverless` over WebSockets, so plain local Postgres
would also need a Neon-compatible WebSocket proxy. Passing these guards locally
would mean impersonating staging, which this milestone does not do. Running
them against a local cluster needs a new loopback "disposable local" target
kind in the guards. That is a change to a safety guard, so it was sent to the
orchestrator for the user's decision rather than made here.

The 12 live-provider tests stay skipped. Running them needs, each with separate
authorization:

- `vercel-artifact-blob-store.integration`: `FORGE_STAGING_BLOB_TEST_TOKEN`, a
  read-write token for the staging private Blob store `store_HCogFKvO1n2cbJw7`.
- `private-files.acceptance`: the same token, plus
  `FORGE_FILE_STORAGE_TEST_DATABASE_FILE` for the staging
  `forge_file_storage_acceptance_v2` database,
  `FORGE_FILE_STORAGE_TEST_MANIFEST`, and two runs with
  `FORGE_FILE_STORAGE_TEST_PHASE=writer` then `reader`.
- `staging-providers.integration`: `FORGE_STAGING_PROVIDER_TEST_ENV`, a JSON
  file with the registered staging provider credentials
  (`STAGING_INTEGRATIONS`, including `POLAR_ACCESS_TOKEN`), whose digests must
  match `staging-credentials.ts`.

Local browser suite: after `playwright install chromium-headless-shell
firefox` (Playwright 1.62.1), `FORGE_FILE_BROWSER_TESTS=1 vitest run
src/application/files/file-preview.browser.test.ts` passed 2 of 2 (Chromium
and Firefox block active HTML and SVG previews). Log:
`.forge/rust-rewrite/milestone-5-file-preview-browser.log` (exit 0).

#### Readiness

`/api/health/ready` returned a fixed 503 until now. It now runs the
reference's `checkWebReadiness` boundaries in the same order, with the same
codes and 5-second bound per check, against the server's own pool:

1. configuration: the deployment profile and the `app` service configuration
   (`CONFIGURATION_INVALID`);
2. database: `SELECT 1` (`DATABASE_UNAVAILABLE`; a host without a database is
   never ready);
3. schema: every migration receipt in `migrations.generated.json`, in order.
   When native agent delivery is composed, `forge_hosted` must also verify
   (`SCHEMA_NOT_READY`);
4. runtime, when agents are enabled: the runtime's `/health/ready` must answer
   `READY`. With `FORGE_RUST_AGENT_TRANSPORT=native` this probes
   `FORGE_NATIVE_AGENT_RUNTIME_URL` instead of the EVE deployment
   (`RUNTIME_UNAVAILABLE`);
5. storage, when private Blob storage is configured (`STORAGE_UNAVAILABLE`).

A host built without operations settings still answers 503
`CONFIGURATION_INVALID`. The operations monitor uses the same function, so
its fallback page now also covers `forge_hosted` and the native runtime.

Native runtime (`forge-agent-runtime`):

- `/health/ready` keeps the reference order. The EVE runtime owned no SQL pool,
  but the native runtime owns its private journal, so its database check runs
  `SELECT 1` and its schema check requires exactly this build's journal
  migrations (version 8).
- `/eve/v1/health` (GET and HEAD) now exists. EVE answers it unconditionally
  with `{"ok":true,"status":"ready","workflowId":…}`; the staging environment
  check reads it as runtime readiness. The native runtime answers the same
  shape, with `workflowId` `forge-native-runtime`, only when its readiness is
  `READY`, and 503 `{"ok":false,"status":"unavailable"}` otherwise.
- The old `/ready` placeholder (503 `rewrite-not-qualified`) is removed.

Tests: a routed web test covers ready, invalid configuration, no database, an
unreachable database, and a native runtime that is ready or not, checking that
the native origin is the one probed. A runtime test covers a migrated journal,
a reachable database without the journal, an unreachable database and invalid
configuration. The runtime CLI test now expects `READY` and `/eve/v1/health`
from the real binary on a migrated journal, and 404 for `/ready`. Run through
`scripts/test-rust-postgres.py --test operations --test configuration --test
health`: 41 passed, 0 failed
(`.forge/rust-rewrite/milestone-5-readiness-tests.log`). Clippy on
`forge-server` and `forge-agent-runtime`, all targets: exit 0
(`.forge/rust-rewrite/milestone-5-readiness-clippy.log`).

#### Migration rehearsal

`node scripts/rehearse-rust-cutover.mjs` rehearses the move from main's
TypeScript app to the Rust server on a disposable loopback PostgreSQL cluster,
then both rollbacks. It needs a detached, installed checkout of main
(`git worktree add --detach .forge/m5-main origin/main`, then `bun install`).
The helper `apps/forge/scripts/rust-cutover-rehearsal.mjs` is copied into that
checkout for the run, so every "main" step runs main's own code. Main's Neon
driver reaches the local cluster through a loopback WebSocket bridge, as
`serve-sla-acceptance.mjs` already does. No `.env` file, provider key or
registered Neon target is read.

Migration order: main (`ae700c3`, after #85 and #88) has 80 migrations, 0000
to `0079_immutable_identity_coverage`. Main's 0079 adds the FOR-31
`forge_immutable_identity` guard to 25 more tables (106 guards in all). This
branch merged main and renumbered its own two migrations after it:
`0080_agent_auto_connection_preference` and `0081_desktop_updater_artifacts`,
with journal timestamps later than main's 0079 (`1797120000000` and
`1797206400000`). Their snapshots are re-chained to main's 0079 snapshot, which
has the same structure as 0078 because it only adds triggers. The first 80
journal entries are byte-identical to main's. Drizzle's migrator, which writes
the same receipts as the guarded release migrator, applies only those two on
top of main's journal. The rehearsal now reads the receipt counts from both
journals instead of hard-coding them.

Before the merge, the same rehearsal ran from the unmerged branch against
`ae700c3`, and 8 checks failed. Its 0079/0080 had earlier timestamps than
main's 0079. Drizzle's migrator then exited 0 and applied nothing (80
receipts, schema unchanged). Rust readiness reported `SCHEMA_NOT_READY`, and
the production preflight blocked. The guarded release migrator would refuse
the same order ("timestamps must be strictly increasing"). The runbook's
"Migration numbering" section turns this into a rule for every main merge.
Log: `.forge/rust-rewrite/milestone-5-rehearsal-unmerged.log`.

Steps and results (run on `f4ac1a0`, which includes main `ae700c3`, #86 and #84;
41 checks passed, 0 failed):

1. Main's migrator applies 80 migrations, and its 106 identity guards are in
   place. Main's readiness and production preflight accept them.
2. Main's own commands seed the data: two users with Better Auth password
   hashes, one workspace, two teams (`createTeam`), six issues
   (`createCanonicalIssue`) and three comments (`commandIssueComment`). An
   EVE-era agent thread with an EVE session ID and a completed run is written
   with SQL, because no EVE deployment runs here. Main's `readCanonicalIssues`
   reads all six back.
3. Backups: `pg_dump -Fc` of the app database (public, drizzle and, after
   cutover, `forge_hosted`) and, separately, the runtime database.
4. Before the rewrite's migrations, Rust's `forge-production-schema` and the
   rewrite's TypeScript preflight both block promotion with the `BLOCKED`
   message.
5. The rewrite's migrator applies exactly 0079 and 0080 (81 receipts). The new
   selection check and the `tar.gz` kind and `updater_signature` column are
   present. The rewrite's readiness and preflight pass. Main's readiness and
   preflight still pass on the expanded schema. Every one of the 107 tables
   has the same row count and content digest as before, except the receipt
   table.
6. `forge-hosted migrate` runs twice (idempotent) and `verify` passes. Public
   data is unchanged. `forge-agent-runtime migrate` runs twice on the separate
   runtime database, which ends at journal versions 1 to 8.
7. With the EVE transport and no EVE deployment, Rust readiness reports 503
   `RUNTIME_UNAVAILABLE`, as it should.
   Agent phase 1 (the runbook's traffic switch) then runs against main's own
   EVE runtime: `services/agent-runtime` from the main checkout, built with
   `eve build` and started with `eve start` on a loopback port in fixture mode
   (`EVE_EVAL_FIXTURE_MODE=true`, `FORGE_ENVIRONMENT=development`). Rust with
   `FORGE_RUST_AGENT_TRANSPORT=eve` and `EVE_AGENT_RUNTIME_URL` pointing at it
   reports `READY`, serves main's issue snapshot and lists the EVE-era thread.
   A new thread's turn runs end to end through EVE: `run.created`,
   `run.routing-resolved` (runtime kind `eve`), `run.started`,
   `assistant.delta`, `assistant.message`, `run.usage` (source `eve`) and
   `run.completed`. Fixture mode bypasses Forge channel authentication with a
   fixed principal and answers with a mock model, so channel-token auth and a
   real provider call are not exercised here. Those stay in the staging
   qualification. Then, with the native transport and the native runtime
   running, the runtime reports `READY` and `/eve/v1/health` ready, and the web
   host reports `READY`.
8. A user seeded by main signs in on Rust with their password. Rust's
   `GET /api/workspace/issues` returns the same snapshot as main's
   `readCanonicalIssues` for the same user: workspace, user, all six records
   field by field, projects and cycles. One difference is expected. Main
   orders records by number only, so equal numbers in different teams have no
   defined order; Rust breaks those ties by id. The check compares in
   (number, id) order and requires Rust's numbers to be non-decreasing.
9. Rust lists the EVE-era thread. Under the native transport, a new turn on
   that thread fails closed over HTTP: the stream ends in `run.failed` with no
   assistant output and no `run.usage`. The run row ends `failed`, the
   runtime journal (`forge_runtime`) is unchanged, and the thread keeps its EVE
   runtime kind and session ID for the later import. The native runtime
   refuses the EVE cursor ("needs migration"), but that text does not reach the
   user. The coordinator treats the refusal as a broken stream, posts
   "connection was interrupted… resumed" once, retries, and then fails with
   "Forge could not complete this run." That is the reference coordinator's
   behaviour, so it is left as is and listed as a caveat in the runbook. The
   unit test `legacy_and_foreign_cursors_and_malformed_approvals_cannot_start_work`
   covers the runtime side.
10. Rust accepts a new issue after cutover.
11. Application rollback: with Rust stopped, main's code reads all seven issues,
    including the one Rust wrote. Dropping `forge_hosted` leaves every public
    table unchanged.
12. Restore rollback: both dumps restore into fresh databases. The app database
    matches the pre-cutover snapshot exactly (80 receipts, no `forge_hosted`),
    and main's readiness accepts it. The 106 identity guards are still there.

Rust ran under main's identity guards throughout. Agent phase 1 and native
runs changed run and thread state, Rust created an issue, and main read
everything back. No guard fired.

Log: `.forge/rust-rewrite/milestone-5-rehearsal.log` (exit 0). Report:
`.forge/rust-rewrite/milestone-5-rehearsal.json`. The dumps stay in
`.forge/rust-rewrite/m5-rehearsal/backups/`; the cluster is deleted.

Not rehearsed:

- Importing EVE conversations into the native journal. 5b built it
  (`forge-hosted eve-import`, PR #87, not merged here). Runbook phase 5 uses
  its procedure: plan, switch to native, apply, parity, plan again. Running it
  on a copy of production is a separately authorized rehearsal step.
- EVE with real channel tokens and a real model. Fixture mode replaces both.
- A production-sized copy. The data set is small and synthetic. Timing for a
  real `pg_dump` and for the two migrations is unknown.
- The guarded production migrator (`runSerializedMigrations`) itself. Its
  target allowlist only accepts registered Neon branches, and this rehearsal
  does not impersonate one. The receipts it writes are the same as drizzle's.

Rewrite TypeScript checks after these changes: `bun run typecheck --force` 3 of
3 (`.forge/rust-rewrite/milestone-5-typecheck.log`); inventory check exit 0.

#### Cutover runbook

[rust-cutover-runbook.md](rust-cutover-runbook.md) gives the production order
of operations, both backup units, the traffic and job switch, the
Electron-to-Tauri transition, monitoring, rollback triggers and steps, and
nine open decisions (D1 to D9). Every production step is marked as needing its
own authorization. None of it has run against production.


#### Browser verification of the SPA served by Rust

`node scripts/spa-local-stack.mjs up --built`: the Rust debug build serves
`apps/forge/dist/spa` on a loopback port, with a disposable PostgreSQL, the
fixture agent runtime and local file storage. Recorded with `carbon browser`
in `.forge/rust-rewrite/milestone-5-browser.mp4`:

- Sign in as a seeded account, then create a workspace.
- Create a team (`/settings/teams/new`).
- Create an issue from the team's Backlog with a description and assignee
  (`PLA-1`), open it, and post a comment.
- Change the commented issue's status to In Progress, reload, and see it
  kept. Open it from My issues and set its priority.
- Send a Forge agent message. The fixture runtime replies.

The browser pass found three defects. None showed up in earlier checks:

1. **Built SPA had no Tailwind utilities.** Tailwind v4 scans from the Vite
   root, and the SPA config's root is `apps/forge/spa`, so the build never saw
   the components under `src/`. `styles.css` was 27 KB in every worktree's
   build and the app rendered unstyled. 4b's styled checks ran on the Vite dev
   server, which picks up classes from the modules it serves. This branch
   first fixed it with `@import "tailwindcss" source("..")` in the shared
   `src/styles.css`. #84 (`e3d1757`) fixed it independently with a stylesheet
   used only by the SPA, `spa/styles.css` (`@source "../src"`). That leaves
   the shared stylesheet and the reference app's build untouched, so this
   branch keeps #84's fix and reverts its own. After the revert, `build:spa`
   produces a 296 KB stylesheet with the utilities (`.flex`, `.gap-2`,
   `.rounded-md`, `.text-muted-foreground`), as it did under this branch's fix
   (297 KB).
2. **Encoded file names were 404.** `spa.rs` matched the raw request path, so
   `/img/Logo%20Forge.png` (the sign-in logo) was not found. Paths are now
   percent-decoded strictly (malformed escapes, non-UTF-8 and NUL are
   rejected) and the traversal checks apply to the decoded path. #84 fixed
   the same bug independently, decoding each segment and also refusing an
   encoded `/` or dot segment. The #84 merge keeps its version and tests, which
   replace this one (`cargo test -p forge-server --lib spa`: 4 passed).
3. **Edits to a commented issue failed** ("The issue could not be saved").
   `contract::Object` mirrors a zod object, but serde_json's `Map::remove`
   swaps the last entry into the gap under `preserve_order`, so every
   normalized object came out with scrambled keys. The client's
   `changesBetween` compares `JSON.stringify` of `comments` before and after
   `issueSchema.parse`, which emits shape order, so any issue with a comment
   refused edits before sending a request. Existing tests compare `Value`s,
   and IndexMap equality ignores order. `Object::finish` now emits the
   declared order, as zod does. New test
   `output_follows_the_declared_key_order_like_a_zod_shape`.

The fixture stack's `/api/health/ready` reports `CONFIGURATION_INVALID`.
That is correct: the stack omits `EVE_AGENT_RUNTIME_URL` and
`FORGE_AGENT_LOCAL_INGEST_SECRET`, which the reference configuration
requires. `READY` with full configuration is covered by the rehearsal.

#### Desktop

The interactive 4e items (sign-in through the callback, restart recovery,
notification click, update dialog buttons, screenshots, React UI in
WKWebView) belong to the session finishing 4e's packaged checks. Running them
here would collide with its trusted local CA and port 47444. They are not
repeated here and are not counted as passes. The non-interactive desktop
coverage (`forge-desktop` unit and IPC tests, updater feed tests) runs in the
gate below.

#### Recovery journal on MinIO

3a2b left "live provider qualification pending" for forge-recovery's R2
deletion journal. `node scripts/qualify-recovery-journal-minio.mjs` now
qualifies its S3 protocol use against a loopback MinIO server.

- MinIO no longer publishes community binaries (`dl.min.io` answers 410). The
  script uses the binary from Homebrew's checksummed bottle
  (`RELEASE.2025-10-15T17-29-55Z`), extracted into the worktree with
  `brew fetch --force-bottle minio`, with no machine-wide install. MinIO runs
  on `127.0.0.1` with random credentials and a throwaway data directory, and
  both are deleted afterwards. No R2 account or credential is read.
- `R2Journal::with_loopback_endpoint` builds the same client against
  `http://127.0.0.1:<port>` and accepts nothing else. No configuration path
  reaches it; `new` and `from_environment` still always target R2. New test
  `only_a_loopback_http_endpoint_replaces_r2` covers the refusals: https,
  `localhost`, other hosts, missing, zero or out-of-range ports, paths,
  userinfo tricks, and the R2 host itself.
- `tests/minio.rs` (`#[ignore]`, run by the script) checks, in order:
  1. A prepared, unpublished operation blocks restore with
     `PublicationPending`.
  2. `complete` with two chunks restores the events in sequence order and
     removes the pending marker.
  3. Replaying the same completion meets HTTP 412 from `If-None-Match: *` on
     every object and succeeds, because the existing records have the same
     effect.
  4. Replaying with a different effect is refused with `Conflict` and changes
     nothing. A store that ignored `If-None-Match` would fail this.
  5. An aborted operation contributes no events.
  6. A journal with another signing key gets `Signature`.
  7. Wrong credentials get `Unavailable`.

Result: 1 of 1 passed (`.forge/rust-rewrite/milestone-5-recovery-minio.log`,
exit 0). Clippy on `forge-recovery --all-targets` is clean. Not covered: R2's
own behaviour and the production bucket's permissions. That needs the R2
credentials and is a separate authorized step.

`rust/reference-inventory.json` was regenerated: `apps/forge/scripts` gained
one source file, the rehearsal helper `rust-cutover-rehearsal.mjs`.

#### Gate fix: the runtime's placeholder `/ready`

The first full gate run of this milestone failed one Rust test:
`forge-agent-runtime --test http`,
`admission_retries_and_ordered_stream_replay_preserve_ids_without_repeating_generation`.
It still asserted the run router's old `/ready` placeholder, which always
answered 503 `rewrite-not-qualified`. This milestone removed that placeholder
when it added the real `/health/ready` and `/eve/v1/health` on the operations
router. The assertion now checks that `/ready` is gone (404). Readiness itself
is asserted in `tests/operations.rs`: 503 when unconfigured or unisolated,
200 `ready` when configured. The same run also failed the inventory check,
before the regeneration above. Every other step passed.

#### Main sync and merges

At the orchestrator's request, this branch does the main sync once, for the
integration run over #83, #84, #86 and #87:

- `origin/main` at `ae700c3` (#85, #88). The rewrite's own migrations were
  renumbered to 0080 and 0081 (see "Migration rehearsal"). The 4e1 note, the
  reference inventory and `migrations.generated.json` follow.
- #86 (5a) at `63b99d8`. Main's #88 carries a port of the same guard, so
  `isolated-test-database.ts`, `serialized-migrations.ts`,
  `migrate-disposable-local.ts` and `neon-local-wsproxy.mjs` keep main's code.
  The two differed only in formatting, import order and a generic's name. Their
  comments now name both runners, `scripts/test-neon-guarded-postgres.py`
  (main's) and `scripts/test-reference-postgres.py` (the gate's), which run the
  same 25 suites. Main fixed the 3 stale suites, so the gate's Neon phase is
  now on by default. `FORGE_GATE_NEON_GUARDED=0` turns it off, and the run then
  prints that the suites were SKIPPED and that this is not a pass.
- #84 (4e follow-ups) at `e3d1757`. 4e2 is still adding interactive results to
  it. `spa.rs` keeps #84's version.

The inventory was regenerated after the merges. The #86 merge had regenerated
it while conflicted files were still listed once per merge stage, which gave a
wrong count. That was corrected in `f4ac1a0`.

5a's numbers before main's fixes (PR #86): 25 files and 567 tests enabled; 540
passed, 6 failed, 21 not run, all from the 3 stale suites. `uploads` and
`file-delivery` (26 tests) stay skipped because they write to the live staging
Blob store. The runbook's live-provider section covers them.

#### Gate status

The integration session runs one quiet gate over #83, #84, #86 and #87, so
this branch does not run its own after the merges. Before the merges, three
full runs, on `e47935c`, `2aa35e7` and `373f93d`, gave:

1. Exit 1, with two failures, both later fixed: the stale inventory and the
   placeholder `/ready` assertion.
2. Exit 1, with one Rust failure,
   `managed_native_runtime::queued_older_approvals_wait_for_drain_and_keep_active_authority_and_history`
   (a generic runtime error, at a load average of about 20). It passed 3 of 3
   when rerun alone.
3. Exit 1, with one JS failure, `recurring-issue-settings.test.tsx` ("removes
   a confirmed deletion…"): a menu item was not found within about 1 s. Rust
   passed 1,032 tests, with 1 ignored (the MinIO test). The JS test passed 3
   of 3 when rerun alone. The branch's only TS change is the Tailwind
   `source` line.

A fourth run died in the 02:13 reboot. No run on this branch has exited 0.
Logs: `.forge/rust-rewrite/milestone-5-rewrite-verify{,-final,-final2}.log`.

### Milestone 5a

Local fixtures for the Neon-guarded database suites. Milestone 5 found that
593 of the gate's 607 skipped JS tests, in 27 files, only accept the Neon
staging branch. With the user's approval, the guards now also accept a
loopback "disposable local" target that the reference runner creates for each
run. No test assertion changed.

#### How the guard was widened

`assertMigrationTarget` in `apps/forge/scripts/lib/serialized-migrations.ts`
takes a new target kind, `disposable-local` (type `DisposableLocalTarget`,
`branchId: null`). It is accepted only when all of these hold:

- `FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN` is set to a 16-hex-digit run ID. Only
  `scripts/test-reference-postgres.py` sets it, with a fresh random ID per run.
  Without it, every local target is rejected.
- The target host is the literal `127.0.0.1` or `[::1]`. `localhost` and any
  other name are rejected, so DNS plays no part.
- The database name is `forge_local_<run ID>_<suffix>`. Databases from another
  run, or with any other name, are rejected.
- The URL has an explicit port and no query string or fragment, so no
  `host=`, `sslmode` or other routing override.
- No production release is passed; a local target never takes one.

The checked-in targets keep their original type (`MigrationTarget`) and their
original checks, with or without the opt-in: exact Neon host, port 5432,
`sslmode=require` or `verify-full`, a `br-` branch ID and the expected
database. `scripts/migrate-database.ts` is unchanged and cannot name the local
kind.

`apps/forge/scripts/lib/isolated-test-database.ts` adds the shared helper:

- `isolatedTestTarget(environment, connection)` returns the checked-in target
  exactly as before, unless the connection's host is loopback. Then it builds
  the local target from the URL, runs `assertMigrationTarget` on it, and points
  this process's Neon driver at the runner's proxy (`neonConfig.wsProxy`,
  plain `ws://`). A non-loopback URL never becomes a local target.
- `assertIsolatedTestConnection` uses the same helper.
- `verifyIsolatedTestIdentity` checks a local target against the server
  itself: `current_database()` must match, `neon.branch_id` must be unset,
  `inet_server_addr()` must be loopback, and the database comment must be
  `forge-disposable-local:<run ID>`, which the runner writes.
- Called without a target (as `integration-fixtures.ts` and
  `database-release-rehearsal.ts` do), it still checks staging, unless the
  runner opted in and the server reports a loopback address with no Neon
  branch. The new `defaultIsolatedTestTarget` holds that rule.
  `applyRehearsalRelease` uses it instead of a hard-coded staging target.

Why it stays safe: staging and production are only ever matched by their
checked-in identities, unchanged. A local target needs a loopback IP literal,
a run ID that only the runner sets, and a database name carrying that run ID.
The server must also confirm loopback and the runner's marker before any
fixture write. Nothing imitates staging: there is no DNS override, no TLS, and
no `neon.branch_id` setting (it stays NULL locally). No run connects to
staging or production.

20 test files changed mechanically: each inline
`{ environment: X, ...DATABASE_TARGETS[X] }` became
`isolatedTestTarget(X, <connection>)`, and the `DATABASE_TARGETS` import
became the helper's import. The other 7 already called
`assertIsolatedTestConnection` and needed no edit.

Guard tests: `apps/forge/scripts/lib/isolated-test-database.test.ts`, 7 tests.
They cover a local target accepted with the opt-in; every local target
rejected without it (including through `runSerializedMigrations` before any
query); other runs' names, non-loopback hosts (`localhost`, `10.0.0.5`,
`127.0.0.2`, the staging host), parameters, implicit ports and a production
release rejected; staging and production behavior unchanged with and without
the opt-in; and the server-side identity checks.

#### Runner and proxy

`scripts/test-reference-postgres.py` can run a second phase after the existing
`bun run test`, under the same machine-wide lock and fixed-port wait. By the
user's decision it is opt-in for now: `FORGE_GATE_NEON_GUARDED=1 bun run
rewrite:verify` runs it, and the default gate skips it with a printed notice.
It becomes mandatory (the flag goes away) once `main` fixes the 3 real failures
below. A separate session ports this runner to `main` and fixes them there.
The phase works like this:

- One fresh cluster on fixed port 56593, owner `forge_reference_test`.
- `scripts/neon-local-wsproxy.mjs` on fixed port 56594: a small Bun relay,
  like Neon's open-source wsproxy, from WebSocket frames to that one Postgres
  port. It refuses any other `address`. `@neondatabase/serverless` reaches
  local Postgres through it unchanged.
- A template database migrated by `apps/forge/scripts/migrate-disposable-local.ts`
  through the same `runSerializedMigrations` (so `drizzle.__drizzle_migrations`
  and the recovery triggers match a real migration). The suites assert that
  ordinary application queries run as the non-owner role
  `forge_staging_web`, so the runner creates that role in the throwaway cluster
  with the grants `for41-migrate-acceptance.ts` gives it. No guard trusts role
  names. The user approved keeping this role, since it only exists in the
  throwaway cluster.
- Each suite runs alone, in its own `vitest run`, against its own database
  copied from the template (or empty, for `serialized-migrations`, which applies
  the history itself). URL suites get the owner URL; credential-file suites get
  a JSON file with `connection` and `applicationConnection`.
  `member-capacity` gets `FORGE_TEST_REUSE_MEMBER_CAPACITY=1`, its documented
  mode for a database whose capacity triggers already exist.

`python3 scripts/test-reference-postgres.py --neon-guarded-only [file ...]`
runs only this phase, for local reruns. The gate passes no arguments.

`uploads.postgres` (19) and `file-delivery.postgres` (7) keep the new guard
but stay skipped: they also write to the staging private Blob store, a live
provider.

#### Results

| Suites | Files | Tests | Result |
| --- | --- | --- | --- |
| Run locally | 25 | 567 | 540 passed, 6 failed, 21 not run (failed `beforeAll`) |
| Live staging Blob provider | 2 | 26 | Skipped |

The failures are real. Each would fail the same way on staging, because the
cause is in the current TypeScript reference, not the fixture:

- `subscription-reconciliation.postgres`, 5 tests: they call
  `getWorkspaceSecuritySnapshot` with `sessionId: "fixture"` and never create
  that session. FOR-39 (`9d625d7`, 29 Oct) made the snapshot require a live
  session row, one day after these tests were written (`bada21c`). Each fails
  with `ApplicationAccessError` from `currentCommandActor`.
- `issues.postgres`, 1 test ("shares team configuration…"): it expects the
  saved cycle settings back byte for byte. Since FOR-69 (`45ec47e`, 5 Nov),
  `saveProductState` adds `"carryover":true` when the input has none.
- `tenant-integrity.postgres`: its `beforeAll` asserts that every primary-key
  table has the `forge_immutable_identity` trigger. 25 tables added after
  FOR-31 (`file_upload_intents` and `saved_views` through `inbox_activity`)
  have none in the migrations, so the assertion fails and its 21 tests do not
  run.

These assertions were left unchanged here, by the user's decision. They will be
fixed on `main` in a separate session.

No Rust comparison path for these suites: they import the TypeScript modules
directly, and the gate has no step that runs JS suites against the Rust host.
The Rust side of the same behavior is covered by its own Postgres tests in
`scripts/test-rust-postgres.py` and the source-fixture checks.

Counts come from the full gate below. `database-release-rehearsal` failed in
the first local run (`.forge/rust-rewrite/5a-neon-local-first.log`), because
`applyRehearsalRelease` still hard-coded the staging target. After the
`defaultIsolatedTestTarget` fix it passes 2 of 2. 22 of 25 files pass; the 3
failing files are the real failures below.

Guard unit tests: `isolated-test-database.test.ts` 7 of 7,
`serialized-migrations.test.ts` and the other `scripts/lib` tests pass (131
passed, 8 environment-skipped). `bun run typecheck` for `apps/forge` passes.
`rust/reference-inventory.json` was regenerated: the `scripts` area gained one
source and one test file.

A first gate on `ef772b7` stopped when the machine's disk filled (289 MB
free; `No space left on device` in the Rust build and the reference step). The
inventory check also failed then, because it had not been regenerated yet
(fixed in `fddd5ef`). Log: `.forge/rust-rewrite/5a-gate.log` (exit 1).

Gate: after space was freed and this worktree's `target/` was cleaned,
`bun run rewrite:verify` on `34a3d74` started at a 1-minute load of 11.6 and
exited 1 after 17 minutes. With `LC_ALL=en_US.UTF-8`, Python 3.12 and rustup's
cargo 1.99.1. All 37 source-fixture checks, rustfmt, Clippy, the three
TypeScript checks and `build:spa` passed. The Rust workspace passed 1,027
tests with 0 failed and 0 ignored. Reference phase: 3,103 app tests passed
(3,096 before plus the 7 guard tests) and 607 were skipped, plus 4 more app
tests, 28 loop scheduler tests and 37 agent runtime tests. No test failed. The
607 are still skipped in that phase; the Neon-guarded phase then ran 25 files:
540 passed, 6 failed and 21 did not run, all from the 3 real failures above.
uploads and file-delivery were reported as skipped. That phase is the step's
only failure, so the gate exits 1. Log: `.forge/rust-rewrite/5a-gate2.log`
(exit 1).

After that run, the user made the Neon phase opt-in (`FORGE_GATE_NEON_GUARDED=1`)
until `main` fixes the 3 failures, and kept the local `forge_staging_web` role.

Gate with the flag off, on `9092c96`: a first run (load 7.6 at the start,
rising above 18) exited 1 on 7 JS tests. All 7 were 5-second timeouts in React
UI suites this change does not touch: `upcoming-cycle`, `review-detail`,
`project-detail` and `preferences-settings`. All 7 passed in the next run,
started a minute later. Log: `.forge/rust-rewrite/5a-gate3.log` (exit 1). The
rerun started at a 1-minute load of 9.9 and exited 0 in 9 minutes. All 37
source-fixture checks, rustfmt, Clippy, the three TypeScript checks and
`build:spa` passed. Rust: 1,027 passed, 0 failed, 0 ignored. JS: 3,103 app
tests passed and 607 were skipped, plus 4, 28 and 37. No test failed. The
runner printed that the Neon-guarded phase was skipped. Log:
`.forge/rust-rewrite/5a-gate4.log` (exit 0).

Neon phase with the flag on, on `9092c96`:
`FORGE_GATE_NEON_GUARDED=1 python3 scripts/test-reference-postgres.py` ran
both phases. The first phase: 3,103 passed, 607 skipped, 0 failed. The
Neon-guarded phase: 22 of 25 files, 540 passed, 6 failed, 21 not run, exactly
the 3 real failures above. uploads and file-delivery were reported as skipped.
Log: `.forge/rust-rewrite/5a-neon-flag-on.log` (exit 1, as expected).

### Milestone 5b

This milestone imports EVE-backed conversations into the native runtime, so
that cutover phase 2 (`FORGE_RUST_AGENT_TRANSPORT=native`) does not strand
them. Until now the native client refused every EVE cursor with "This
conversation needs migration before using the native runtime", and the EVE
transport refuses every `native-v1.` cursor. The import reads only the app's
own ledger (`agent_threads`, `agent_runs`, `agent_events`, `agent_approvals`,
`agent_attachments`). It never calls EVE.

Built:

- `forge-agent-runtime`:
  - `engine::State::imported` builds a completed head from an AI SDK history,
    with the current system instructions and the carried usage. It rejects an
    empty history, a history not starting with a user message, a system
    message, an empty binding field, and any assistant tool call that the next
    tool message does not answer. It then runs the same `validate_structure`
    check (`request::build_for`) as every native state. So an imported history
    is a provider request that the native runtime has already accepted.
  - `journal::Store::import_conversation` writes the conversation and one
    completed root session in one transaction, under a per-conversation
    advisory lock. Re-running it with the same history is `Unchanged`. It
    replaces an existing runtime conversation only when that conversation's
    root `initial_hash` belongs to one of this thread's recorded import
    attempts. Anything else is `CONFLICT`, so it never overwrites native history
    it did not write. `imported_head` and `discard_import` support parity and
    rollback. `discard_import` deletes only a conversation whose only session
    is the import.
- `forge-server::eve_import`:
  - It adds a private app schema `forge_eve_import` (versioned like
    `forge_hosted`) with one receipt per thread. A receipt holds the EVE
    cursor, head run, run count, native cursor, history fingerprint, every
    attempt's fingerprint, a JSON report and the state `prepared`, `imported`
    or `rolled-back`.
  - `ledger` loads and classifies a thread without writing. `history`
    materializes it. `parity` re-renders both sides independently and compares
    them.
- `forge-hosted eve-import <migrate|verify|plan|apply|parity|rollback>`: the
  operator command. Flags:
  - `--workspace`, `--thread` (repeatable), `--after <thread id>`,
    `--batch-size 1..1000` (default 100) and `--max-batches`
  - `--allow-diverged`, `--without-attachment-bytes`, `--skip-parity` and
    `--confirm-environment <FORGE_ENVIRONMENT>`

  It needs `DATABASE_URL` and `FORGE_ENVIRONMENT` (the existing
  `operator::database_url` rules), plus `FORGE_RUST_RUNTIME_DATABASE_URL`.
  `apply` and `rollback` outside `development` require
  `--confirm-environment` equal to `FORGE_ENVIRONMENT`
  (`ENVIRONMENT_NOT_CONFIRMED`). `apply` reads attachment bytes through the
  app's `Storage::from_config`, so it needs the app's blob configuration
  (`ATTACHMENT_STORAGE_UNAVAILABLE` otherwise). In development, it reads local
  files under `FORGE_AGENT_ARTIFACT_DIRECTORY` (default
  `.forge/agent-artifacts`, relative to the working directory).

  Output is NDJSON: one line per thread (`threadId`, `workspaceId`, `class`,
  `action`, `reason`, `runs`, `events`, `stats`, `parity`), a `batch` line with
  `next` (the `--after` value to resume from), then a `summary` line with
  `classes`, `actions` and `totals`. The command exits 0 when clean, 2 when any
  thread `failed`, gave a parity `mismatch`, or had parity other than `ok`, and
  1 with `{"code":…}` on stderr for a configuration or schema error.
- `scripts/test-rust-postgres.py` creates `forge_rust_eve_import` from the
  reference migrations and exports
  `FORGE_RUST_EVE_IMPORT_TEST_DATABASE_URL`.
- `forge-server` now depends on `forge-agent-runtime` as a normal dependency,
  not only a dev-dependency. `Cargo.lock` is unchanged.

Classification (`plan` reports it, and every other command re-checks it under
the thread lock):

| Class | Action | Meaning |
| --- | --- | --- |
| `importable` | `would-import` / `imported` | EVE cursor, no open work |
| `resumable` | same | a `prepared` receipt from an interrupted apply |
| `rolled-back` | same | imported before, then rolled back; EVE continued |
| `already-imported` | skipped | the cursor is the receipt's native cursor |
| `no-session`, `native`, `not-eve` | skipped | nothing to import |
| `loop` | skipped | loop-owned thread (`loop_runs.thread_id` or a `loopRunId` selection) |
| `managed` | skipped | pinned by native hosted delivery (`forge_hosted.threads`) |
| `active-run` | refused | a run is created, connecting, running or reconnecting |
| `pending-input` | refused | an approval is pending or approved-but-unconsumed, or a waiting run is not a superseded EVE question |
| `invalid-cursor` | refused | the cursor is not a decodable EVE cursor |
| `invalid-history` | refused | no runs, no provider/model binding, or the history cannot be materialized (`reason` names why) |
| `diverged` | refused | imported, but the cursor no longer matches the receipt |

Apply, per thread:

1. Take a session advisory lock on the thread. A second operator gets `busy`
   and changes nothing.
2. Load and classify. Read attachment bytes, checking size and checksum.
   Materialize, build `State::imported`, and fingerprint the result. The
   fingerprint covers the thread, EVE cursor, head run, provider, model, usage
   and history.
3. Write a `prepared` receipt in a transaction. Before writing, re-check that
   the cursor, run IDs and states, event count and open approvals are
   unchanged (`changed` otherwise).
4. Write the runtime conversation (idempotent, see above).
5. In one app transaction, re-check the same facts. Then
   `UPDATE agent_threads SET runtime_session_id = native WHERE
   runtime_session_id = eve`, and mark the receipt `imported`. This is the
   per-thread atomic commit. A crash before it leaves EVE in charge and a
   `prepared` receipt. The next `apply` resumes the thread, replacing its own
   runtime copy (`resumable`).
6. Unless `--skip-parity` is given, run parity.

The synthetic runtime run ID is the thread's last app run ID. The native
cursor is a settled, delivery-complete cursor for that run at generation 1.
The app's continuation checks (`certified_input_continuation`) therefore see a
real completed run of this thread, and the next native turn is admitted as an
ordinary continuation of a completed parent. It inherits the history and the
usage total.

History:

- Each app run becomes one turn. The user message comes from `run.created`,
  with its attachments.
- The assistant text comes from `assistant.message`, or from the accumulated
  `assistant.delta` when the message never finished.
- Tool calls come from `tool.started`, `code.started`, `file.search.started`
  and `file.patch.proposed`. Results come from `tool.completed`, `tool.failed`,
  `code.completed`, `file.search.completed`, `file.read` and
  `file.patch.applied`, grouped into AI SDK assistant steps.
- Nested `execute_program` sub-calls (`programCallId`) stay inside their
  program's result, as in 3b5v.
- A result delivered in a later run is placed right after the step that
  called it. This covers a question answered by the next composer message.
- A rejected `tool.failed` becomes `execution-denied`.
- A call with no result in the ledger gets 3b5v's interrupted outcome
  (`error-text`: "The previous run ended before this tool's outcome could be
  confirmed. …"). An unanswered `ask_question` call becomes `execution-denied`
  ("The question was not answered before the conversation continued.").
- Attachments are resolved as in 3b5v. Images and PDFs are inlined as provider
  file parts, newest first, within 2 MiB of base64. Any other attachment
  becomes a text placeholder that gives the name and the reason: unsupported
  type, deleted, expired, content unavailable, integrity check failed, or size
  budget.
- Whole turns are kept newest first within 512 KiB of history text. When older
  turns are dropped, the first kept user message starts with "[Earlier
  messages in this conversation were not carried over when it moved to the
  new agent runtime.]". A single turn over 2 MiB makes the thread
  `invalid-history` (`turn-too-large`).
- The native runtime then compacts as usual (100,000-token threshold) on the
  first native turn.
- Usage carried is the sum of `agent_runs.input_tokens` and `output_tokens`.
  It becomes the native budget's prior usage.

Not carried over, by design:

- EVE's private state: its compaction summaries, reasoning items, provider
  item IDs and continuation tokens. They are not in the app ledger. The native
  model sees the public transcript.
- EVE budget grants (`run.budget` approvals). The native budget starts from
  the carried usage with no grant.
- A child agent's internal history. Only the parent's `agent` call and its
  result are carried.
- Attachments that are expired, deleted, unsupported, failing their checksum,
  or beyond the 2 MiB budget. Each one becomes a placeholder.
- Turns beyond the 512 KiB history budget. A marker shows that older turns
  were dropped.
- Tool names outside `[A-Za-z0-9_-]{1,64}`, and results with no named call.
  Providers reject both, so such threads are refused as `invalid-history`
  (`tool-name`, `tool-result-without-call`) rather than renamed or dropped.
- Loop-owned and hosted-managed threads are skipped. They are not
  EVE-continued conversations.

In-flight approvals and pending questions are not imported. A thread with an
active run, a pending or approved-but-unconsumed approval, or a waiting run
(other than a superseded EVE question) is refused. It must finish on EVE
first: answer, approve, deny or cancel it in phase 1, then re-run `plan`.
Superseded EVE questions are the `ask_question` waits that EVE's composer
reply answered in a later run. They are importable, as the app already
treats them.

Parity re-reads the ledger with its own renderer, independent of the
materializer. For each kept turn it compares:

- the user text and attachment count;
- the final assistant text;
- the calls (ID, name, input);
- each call's outcome (`result`, `denied` or `missing`).

The other side is the stored runtime head. Parity also checks:

- the cursor names the head, and the runtime conversation exists, is unmanaged
  and has the receipt's fingerprint;
- the phase is `Complete`;
- the usage equals the ledger usage over the imported runs;
- the continuation history equals the stored messages.

Results:

- `verified`.
- `verified-advanced`: native turns continued after the import. The imported
  head is still checked.
- `mismatch`, with the first difference.

Rollback:

- It runs only on `imported` receipts.
- It restores the receipt's EVE cursor and marks the receipt `rolled-back`.
- It is refused while a run, approval or question is open. This uses the same
  rule as import, checked again inside the transaction against the run IDs
  and states.
- It is refused when native turns continued the conversation, unless
  `--allow-diverged` is given (`rolled-back-diverged`, "runtime history
  retained"). After a diverged rollback, EVE's context does not contain the
  native turns. They remain in the app's thread and in the ledger.
- An unreferenced runtime copy is discarded. A later `apply` re-imports from
  the ledger, including EVE turns added after the rollback.

Tests:

- `forge-server/tests/eve_import.rs` has 8 PostgreSQL tests. They use a
  disposable app database (`forge_rust_eve_import`) and the native runtime
  database from 3b5v's fixture, with a scripted model and an in-memory blob
  store:
  - `imports_rich_history_with_parity_and_continues_on_the_native_runtime`.
    One thread with 6 runs:
    - a tool call with a JSON result;
    - an approved call and a denied call;
    - a superseded `ask_question` answered in the next run;
    - a child-agent (`agent`) call, and an `execute_program` whose result
      carries nested sub-calls (`programCallId`, left inside the result);
    - a failed run with an unresolved call, and a cancelled run with partial
      text;
    - PNG (inlined), expired PDF and text attachments.

    It checks the exact stored messages, stats (8 calls, 1 unresolved, 1
    denied, 1 inlined and 2 placeholder attachments) and usage (720/180).
    Re-applying changes nothing. A native turn is then accepted with the whole
    history in the model prompt, parity reports `verified-advanced`, and
    rollback is refused and then `rolled-back-diverged`.
  - `refuses_in_flight_threads_and_skips_threads_without_eve_history`. Eleven
    threads cover every refused class plus the `no-session`, `native`,
    `not-eve`, `loop` and `managed` skips, including an approved grant on an
    older run. No thread is written. The other tests cover `resumable`,
    `rolled-back`, `already-imported` and `diverged`.
  - `resumes_after_crashes_and_serializes_concurrent_operators`:
    - a `prepared` receipt with no runtime copy resumes;
    - a stale runtime copy from a recorded attempt is replaced;
    - a foreign runtime conversation is never replaced, and its thread stays
      on EVE as `failed`;
    - two concurrent `apply` calls import each thread once.
  - `rollback_restores_eve_and_reimport_replaces_the_runtime_copy`. A running
    native run blocks rollback, and so does a waiting approval. Rollback
    discards the runtime copy. EVE then continues, re-import picks up the new
    turn, and the next native prompt has both.
  - `parity_detects_runtime_tampering_and_cursor_drift`.
  - `very_long_histories_are_bounded_and_compact_on_the_next_native_turn`. A
    300-turn history keeps fewer than 100 turns and carries the marker. The
    next native turn sends a compaction request before answering.
  - `reference_eve_event_corpus_materializes_or_is_rejected_explicitly`. All
    460 valid EVE normalizer cases from `rust/reference-fixtures.json` were
    replayed as one-run ledgers:
    - 428 materialize and pass `State::imported`.
    - 16 are refused for `tool-name` (dotted fixture tool names such as
      `teams.get`).
    - 16 are refused for `tool-result-without-call` (result fragments with no
      start event and no name).
  - `operator_command_needs_explicit_databases_and_confirmed_writes`. It drives
    the real `forge-hosted` binary through `INVALID_CONFIGURATION`, `plan`
    NDJSON, `ENVIRONMENT_NOT_CONFIRMED` on staging,
    `ATTACHMENT_STORAGE_UNAVAILABLE`, `apply`, `parity` and `rollback`.
- `forge-agent-runtime/tests/import.rs` has 2 tests of `State::imported`:
  binding-checked restore, and rejection of invalid histories, including an
  unanswered tool call and a text file part.

Log: `.forge/rust-rewrite/milestone-5b-eve-import-tests.log` (10 passed,
exit 0).

Nothing here ran against production or staging. Every database was a
disposable loopback cluster from `scripts/test-rust-postgres.py`.

Phase 2 runbook requirements. The EVE transport refuses native cursors, and
the native transport refuses EVE cursors. A thread is therefore usable only on
the transport that matches its cursor. Run the import in a short window with
agent starts paused.

1. Before the window: `forge-hosted eve-import migrate`, then `plan` over all
   workspaces. Keep the summary. Require:
   - `classes` has no `active-run`, `pending-input`, `invalid-cursor`,
     `invalid-history` or `diverged`, or each such thread is on a list the
     operator explicitly accepts;
   - `actions.failed` is 0.

   Finish open approvals and questions on EVE, then re-plan.
2. In the window: switch `FORGE_RUST_AGENT_TRANSPORT` to `native`, then run
   `apply --confirm-environment <env>` with parity on (no `--skip-parity`).
   Require exit 0, `actions.failed` 0, `actions.changed` 0 after a rerun, and
   every `imported` line with `"parity":"ok"`.
3. Run `parity` over all workspaces. Require exit 0, `actions.mismatch` 0, and
   `verified` plus `verified-advanced` equal to the number of `imported`
   receipts. Run `plan` again. Require `importable`, `resumable` and
   `rolled-back` to be 0, which catches threads that EVE created during the
   window.
4. Keep the three summaries with the cutover record.

Reversal: switch `FORGE_RUST_AGENT_TRANSPORT` back to `eve`, then run
`rollback --confirm-environment <env>`. Require exit 0 and no `refused`
threads; finish any open native approval first. Use `--allow-diverged` only
after accepting that native turns since the switch stay out of EVE's context.
A later `apply` re-imports from the ledger.

Gate: `bun run rewrite:verify` on `02addfe` plus this section exited 0 in
about 7 minutes. It ran with `LC_ALL=en_US.UTF-8`, Python 3.12 and rustup's
cargo 1.99.1, at a 1-minute load average of 6.7 at the start. All 37
source-fixture checks, rustfmt, Clippy and the three TypeScript checks passed.
The Rust workspace passed 1,037 tests with 0 failed and 0 ignored: gate 2's
1,027 plus the 10 above. JS: 3,096 app tests passed and 607 were skipped, plus
4 more app tests, 28 loop scheduler tests and 37 agent runtime tests. The
skipped tests are the existing environment-gated suites in 31 files. The SPA
build passed. Log: `.forge/rust-rewrite/milestone-5b-gate.log` (exit 0).

An earlier run exited 1 only because this worktree had no `node_modules`
(`tsc` and `vite` not found). Its Rust step had already passed all 1,037 tests.
`bun install --frozen-lockfile` fixed it, with no lockfile change. Log:
`.forge/rust-rewrite/milestone-5b-gate-no-node-modules.log`.

Not run: the import against a copy of production or staging data. Phase 2's
rehearsal must run `plan` on such a copy first. It must also check the class
counts, the `invalid-history` reasons, and the `attachmentsOmitted` and
`omittedTurns` totals before cutover.

### Integration gate 3

A third integration branch, started from `ba42a3e` (#82 merged), merged in
order, each with a merge commit:

- #83 (milestone 5) at `05bf496`. It already contained `origin/main` at
  `ae700c3`, #86 (5a) and #84 at `e3d1757`.
- #87 (5b) at `d3ade71`.
- #84 at `e3d1757`, its head when this run started. It was already in #83, so
  the merge was a no-op.
- #83's later head `e0b024e`. It only drops #83's own SPA stylesheet change
  and keeps #84's `apps/forge/src/styles.css`, which now matches #84 exactly.

The only conflict was `docs/rust-rewrite.md`: #83 and #87 both added rows to
the milestone table and sections after "Integration gate 2". Every row and
section was kept, in milestone order. No code conflicted.
`scripts/test-rust-postgres.py` merged cleanly. It keeps #87's
`FORGE_RUST_EVE_IMPORT_TEST_DATABASE_URL` database.

Migrations: #87 adds no drizzle migration and does not touch the reference
inventory or `migrations.generated.json`. Its `forge_eve_import` schema is
installed by `forge-hosted eve-import migrate`. Nothing was renumbered. The
journal has 82 entries, ending with main's `0079_immutable_identity_coverage`
(`1797034110972`), then the rewrite's `0080_agent_auto_connection_preference`
(`1797120000000`) and `0081_desktop_updater_artifacts` (`1797206400000`). The
timestamps strictly increase. On a fresh disposable cluster and `4b74402`
(same migrations and Rust code as the gated commit), drizzle's migrator applied
all 82, with 82 receipts and the last one at `1797206400000`. 0080 and 0081 are
present, and there are 106 `forge_immutable_identity` triggers.
`forge-production-schema` printed "Verified required production migration
receipts". `forge-agent-runtime migrate`, `forge-hosted migrate`,
`forge-hosted verify`, `forge-hosted eve-import migrate` and
`forge-hosted eve-import verify` each exited 0. Log:
`.forge/rust-rewrite/integration3-fresh-db.log`.

A first gate on `4b74402` was stopped during Clippy, before any test ran, to
merge `e0b024e`. Log:
`.forge/rust-rewrite/integration3-gate-stopped-for-e0b024e.log`.

Gate: `bun run rewrite:verify` on `da84ef9` exited 0 in 12.5 minutes, with
`LC_ALL=en_US.UTF-8`, Python 3.12, rustup's cargo 1.99.1, and the Neon phase on
(the default; `FORGE_GATE_NEON_GUARDED` unset). The 1-minute load average was
8.1 at the start. It peaked near 30 while the gate linked its own Rust tests.
No other session was building. Results by phase:

- Source checks: all 36 reference and inventory checks, rustfmt and Clippy
  passed.
- Rust workspace: 1,043 passed, 0 failed, 1 ignored. The ignored test is
  `the_journal_protocol_holds_on_an_s3_compatible_store`, which needs a
  loopback MinIO (see milestone 5, "Recovery journal on MinIO"). The count
  includes 5b's 8 `eve_import` and 2 `import` tests, and `forge-desktop`'s
  tests, 7 of them `load_failure`.
- JS reference phase: 3,103 app tests passed and 608 were skipped, in 31
  skipped files. Also passed: 4 more app tests, 28 loop scheduler tests and 37
  agent runtime tests. The desktop contract tests passed:
  `tauri-bridge-contract` 7 of 7 and `desktop-auth-contract` 5 of 5. Earlier
  gates skipped 607. The extra one is the test main's #88 added to the
  Neon-guarded `tenant-integrity.postgres.test.ts`.
- Neon-guarded phase on disposable local PostgreSQL: 25 of 25 files passed,
  568 tests, 0 failed. This matches the reference count of 25 files and 568
  tests. Each file ran against its own database cloned from a template with
  82 of 82 migrations. The three suites that were stale before main's fixes
  passed: `subscription-reconciliation` 62, `issues` 147 and
  `tenant-integrity` 22.
- Typecheck and `build:spa` passed.

No test failed or timed out, so nothing needed a fix commit.

Skips, which are not passes: of the reference phase's 608 skipped tests, the
Neon phase ran 568. The runner printed "Skipped (live staging Blob provider)"
for `uploads.postgres.test.ts` (19) and `file-delivery.postgres.test.ts` (7),
which write to the live staging Blob store. The other 14 are environment-gated
suites that need live providers. One Rust test (MinIO) was ignored. Log:
`.forge/rust-rewrite/integration3-gate.log` (exit 0).

Tauri release build on the same commit:
`FORGE_DESKTOP_APP_ORIGIN=https://app.forge.example bun run desktop:tauri:build`
built `target/release/Forge` in 1 minute 19 seconds (exit 0, no warnings). The
binary contains the fixture origin once and not the development origin
`http://localhost:3000`. Its only loopback string, `http://127.0.0.1:`, is the
ChatGPT OAuth callback. Log: `.forge/rust-rewrite/integration3-tauri-build.log`.

Not covered by this gate: `desktop:tauri:bundle`, 4e's interactive packaged
checks, the live-provider suites above, the EVE import against a copy of
production or staging data, and every production step. On this result, 5a and
5b are marked Passed. Milestone 5 stays In progress. Its remaining items are the
runbook's sign-offs D1 to D10, the live-account checks, and the production
steps, each of which needs the user's authorization.
