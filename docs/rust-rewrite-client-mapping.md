# Milestone 4a: React server calls mapped to Rust

This is the inventory behind milestone 4a in [rust-rewrite.md](rust-rewrite.md).
It maps every server function and API route that the retained React app uses
to the Rust endpoint that now serves it.

## How the UI reaches Rust

Each server function keeps its exported name, call shape and return type.
The export is `serverCall<typeof Start.XOnStart>(XOnRust)` from
`apps/forge/src/lib/server-transport/transport.ts`. Since 4b the
`createServerFn` definition lives in a `*.start.ts` companion next to the
module (for example `team-state.start.ts`), which registers it with
`provideStart(X, XOnStart)`. The module itself imports the companion only as
a type. Only the Start router (`src/router.tsx`, through
`src/lib/server-transport/start-functions.ts`) imports the companions, so the
TanStack Start reference keeps its server functions and the standalone SPA
build never contains them.

- `serverTransport()` picks the backend for each call. It returns `rust` only in
  the browser and only when `VITE_FORGE_SERVER_TRANSPORT=rust`. Otherwise it
  returns `start`, so the TypeScript app stays runnable as the behavioral
  reference. The SPA build (`vite.spa.config.ts`) defines the variable as
  `rust`. A `start` call with no registered Start function rejects with "This
  server call has no TanStack Start implementation in this build.".
- `rustRequest` sends a same-origin `fetch` with `credentials: "same-origin"`
  inside `inProtectedSession`. A sign-out or workspace switch aborts it, and a
  late response rejects with "The active session changed.", exactly like the
  `protectedSession` middleware.
- Failures throw `ServerCallError`. Its message is "The request could not be
  completed.", the sanitized message every server-function error already had,
  and it keeps the Rust `status`, `code` and `detail`. Callers that branched on
  `error.code` (for example `DEFINITION_CONFLICT`) keep working.
- `rustCommand` adds `workspaceId` and `sessionId` for the Rust command
  endpoints whose TypeScript input never carried them (calls, templates,
  recurring issues). It reads them from `GET /api/workspace/features` once per
  protected-session epoch.
- `inBand` turns a Rust refusal into the result object the server function
  returned from its own `try` block (`{ ok: false, message }`, loop
  `{ status: "rejected" }`, team access results). A 401 still throws, like the
  session check that ran before those blocks.
- Server functions that returned `JSON.stringify(…)` still return a string: the
  adapter re-serializes the Rust JSON.
- `Wire<T>` types the JSON on the wire. Dates arrive as ISO strings, so any
  adapter whose server function returned a `Date` fails to typecheck.

There are no generated TanStack RPC identifiers anywhere in this path.

## Server functions (111 calls in 39 modules)

| Module                           | Server function                     | Rust endpoint                                                                                       | Notes                                                                                                     |
| -------------------------------- | ----------------------------------- | --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `account-preference-state.ts`    | `loadAccountPreferences`            | `GET /api/workspace/preferences`                                                                    |                                                                                                           |
| `account-preference-state.ts`    | `loadStartedAssignmentAvailability` | `GET /api/workspace/preferences/started-assignment`                                                 | **new Rust endpoint in 4a**                                                                               |
| `account-preference-state.ts`    | `saveAccountPreferences`            | `POST /api/workspace/preferences`                                                                   |                                                                                                           |
| `api-key-state.ts`               | `createWorkspaceApiKey`             | `POST /api/workspace/api-keys`                                                                      |                                                                                                           |
| `api-key-state.ts`               | `listWorkspaceApiKeys`              | `GET /api/workspace/api-keys`                                                                       |                                                                                                           |
| `api-key-state.ts`               | `loadWorkspaceApiKeyPolicy`         | `GET /api/workspace/api-keys/policy`                                                                |                                                                                                           |
| `api-key-state.ts`               | `revokeWorkspaceApiKey`             | `POST /api/workspace/api-keys/revoke`                                                               | refusals returned in-band                                                                                 |
| `auth-state.ts`                  | `getAuthState`                      | `GET /api/workspace/auth-state`                                                                     | **new Rust endpoint in 4a**                                                                               |
| `billing-state.ts`               | `loadWorkspaceBilling`              | `GET /api/workspace/billing`                                                                        |                                                                                                           |
| `calls-state.ts`                 | `addNote`                           | `POST /api/workspace/calls/notes`                                                                   | adds `workspaceId`/`sessionId`                                                                            |
| `calls-state.ts`                 | `connectMeetingProvider`            | `POST /api/workspace/calls/connect`                                                                 | adds `workspaceId`/`sessionId`                                                                            |
| `calls-state.ts`                 | `disconnectMeetingProvider`         | `POST /api/workspace/calls/disconnect`                                                              | adds `workspaceId`/`sessionId`                                                                            |
| `calls-state.ts`                 | `generateCallRecap`                 | `POST /api/workspace/calls/summary`                                                                 | adds `workspaceId`/`sessionId`                                                                            |
| `calls-state.ts`                 | `loadCall`                          | `POST /api/workspace/calls/read`                                                                    | adds `workspaceId`/`sessionId`                                                                            |
| `calls-state.ts`                 | `loadCalls`                         | `POST /api/workspace/calls`                                                                         | adds `workspaceId`/`sessionId`                                                                            |
| `calls-state.ts`                 | `syncMeetingCalls`                  | `POST /api/workspace/calls/sync`                                                                    | adds `workspaceId`/`sessionId`                                                                            |
| `calls-state.ts`                 | `updateCallAction`                  | `POST /api/workspace/calls/actions`                                                                 | adds `workspaceId`/`sessionId`                                                                            |
| `calls-state.ts`                 | `updateCallRetention`               | `POST /api/workspace/calls/retention`                                                               | adds `workspaceId`/`sessionId`                                                                            |
| `calls-state.ts`                 | `uploadCall`                        | `POST /api/workspace/calls/import`                                                                  | adds `workspaceId`/`sessionId`                                                                            |
| `canonical-issue-state.ts`       | `importCanonicalProjectState`       | —                                                                                                   | Not in the SPA (4b): no UI caller. Kept only in `canonical-issue-state.start.ts` for the Start reference. |
| `canonical-issue-state.ts`       | `loadCanonicalIssues`               | `GET /api/workspace/issues`                                                                         | re-serialized to the JSON text the server function returned                                               |
| `canonical-issue-state.ts`       | `loadIssueDetail`                   | `POST /api/workspace/issues/detail`                                                                 | re-serialized to the JSON text the server function returned; **new Rust endpoint in 4a**                  |
| `canonical-issue-state.ts`       | `loadIssueQuery`                    | `POST /api/workspace/issues/query`                                                                  | re-serialized to the JSON text the server function returned                                               |
| `canonical-issue-state.ts`       | `persistCanonicalIssue`             | `POST /api/workspace/issues`                                                                        | re-serialized to the JSON text the server function returned                                               |
| `canonical-issue-state.ts`       | `persistCanonicalIssueEdits`        | `POST /api/workspace/issues/edit`                                                                   | re-serialized to the JSON text the server function returned                                               |
| `custom-emoji-state.ts`          | `listCustomEmojis`                  | `GET /api/workspace/emojis`                                                                         | **new Rust endpoint in 4a**                                                                               |
| `custom-emoji-state.ts`          | `removeCustomEmoji`                 | `POST /api/workspace/emojis/remove`                                                                 | **new Rust endpoint in 4a**                                                                               |
| `custom-emoji-state.ts`          | `uploadCustomEmoji`                 | `POST /api/workspace/emojis`                                                                        | **new Rust endpoint in 4a**                                                                               |
| `cycle-state.ts`                 | `loadSharedTeamCycles`              | `POST /api/workspace/cycles`                                                                        |                                                                                                           |
| `default-home-state.ts`          | `loadDefaultHome`                   | `GET /api/workspace/default-home`                                                                   | **new Rust endpoint in 4a**                                                                               |
| `desktop-release-state.ts`       | `loadPromotedDesktopRelease`        | `GET /api/desktop/releases/promoted`                                                                | **new Rust endpoint in 4a**                                                                               |
| `document-state.ts`              | `loadDocumentHistory`               | `POST /api/workspace/documents/history`                                                             | re-serialized to the JSON text the server function returned                                               |
| `document-state.ts`              | `loadSharedDocuments`               | `POST /api/workspace/documents/read`                                                                | re-serialized to the JSON text the server function returned                                               |
| `document-state.ts`              | `persistSharedDocument`             | `POST /api/workspace/documents`                                                                     | re-serialized to the JSON text the server function returned                                               |
| `feature-state.ts`               | `loadFeatureAvailability`           | `GET /api/workspace/features`                                                                       | **new Rust endpoint in 4a**                                                                               |
| `import-execution-state.ts`      | `bindLegacyImportFile`              | `POST /api/workspace/imports/file`                                                                  | re-serialized to the JSON text the server function returned                                               |
| `import-execution-state.ts`      | `downloadLegacyImportReport`        | `POST /api/workspace/imports/report`                                                                | re-serialized to the JSON text the server function returned                                               |
| `import-execution-state.ts`      | `executeLegacyImport`               | `POST /api/workspace/imports/batch`                                                                 | re-serialized to the JSON text the server function returned                                               |
| `import-execution-state.ts`      | `loadLegacyImport`                  | `POST /api/workspace/imports/read`                                                                  | re-serialized to the JSON text the server function returned                                               |
| `import-execution-state.ts`      | `loadLegacyImports`                 | `POST /api/workspace/imports`                                                                       | re-serialized to the JSON text the server function returned                                               |
| `import-execution-state.ts`      | `pauseLegacyImport`                 | `POST /api/workspace/imports/pause`                                                                 | re-serialized to the JSON text the server function returned                                               |
| `import-execution-state.ts`      | `prepareLegacyImport`               | `POST /api/workspace/imports/prepare`                                                               | re-serialized to the JSON text the server function returned                                               |
| `import-execution-state.ts`      | `reconcileLegacyImport`             | `POST /api/workspace/imports/cutover`                                                               | re-serialized to the JSON text the server function returned                                               |
| `import-execution-state.ts`      | `resolveLegacyImport`               | `POST /api/workspace/imports/choose`                                                                | re-serialized to the JSON text the server function returned                                               |
| `import-execution-state.ts`      | `retryLegacyImport`                 | `POST /api/workspace/imports/retry`                                                                 | re-serialized to the JSON text the server function returned                                               |
| `issue-comment-state.ts`         | `loadCommentMentions`               | `POST /api/workspace/issues/mentions`                                                               |                                                                                                           |
| `issue-comment-state.ts`         | `persistIssueComment`               | `POST /api/workspace/issues/comment`                                                                | re-serialized to the JSON text the server function returned                                               |
| `issue-definition-state.ts`      | `loadIssueDefinitions`              | `GET /api/workspace/issue-definitions`                                                              |                                                                                                           |
| `issue-definition-state.ts`      | `persistIssueDefinitions`           | `POST /api/workspace/issue-definitions`                                                             |                                                                                                           |
| `issue-engagement-state.ts`      | `persistIssueEngagement`            | `POST /api/workspace/issues/engagement`                                                             | re-serialized to the JSON text the server function returned                                               |
| `issue-file-state.ts`            | `persistIssueFiles`                 | `POST /api/workspace/issues/files`                                                                  | re-serialized to the JSON text the server function returned; **new Rust endpoint in 4a**                  |
| `issue-history-state.ts`         | `loadIssueHistory`                  | `POST /api/workspace/issues/history`                                                                |                                                                                                           |
| `issue-lifecycle-state.ts`       | `loadInactiveIssues`                | `POST /api/workspace/issues/inactive`                                                               | re-serialized to the JSON text the server function returned                                               |
| `issue-lifecycle-state.ts`       | `persistIssueLifecycle`             | `POST /api/workspace/issues/lifecycle`                                                              | re-serialized to the JSON text the server function returned                                               |
| `issue-relationship-state.ts`    | `loadIssueRelationships`            | `POST /api/workspace/issues/relationships`                                                          | re-serialized to the JSON text the server function returned                                               |
| `issue-relationship-state.ts`    | `persistIssueRelationship`          | `POST /api/workspace/issues/relationship`                                                           | re-serialized to the JSON text the server function returned                                               |
| `issue-relationship-state.ts`    | `searchIssueRelationships`          | `POST /api/workspace/issues/relationship-search`                                                    | re-serialized to the JSON text the server function returned                                               |
| `legacy-import-state.ts`         | `loadLegacyPreviewContext`          | `GET /api/workspace/imports/preview-context`                                                        | **new Rust endpoint in 4a**                                                                               |
| `loop-state.ts`                  | `loadTeamLoops`                     | `POST /api/workspace/loops/read`                                                                    | re-serialized to the JSON text the server function returned                                               |
| `loop-state.ts`                  | `persistTeamLoop`                   | `POST /api/workspace/loops`                                                                         | re-serialized to the JSON text the server function returned; refusals returned in-band                    |
| `member-state.ts`                | `inviteWorkspaceMember`             | `POST /api/workspace/invitations`                                                                   | refusals returned in-band                                                                                 |
| `member-state.ts`                | `loadWorkspaceAccess`               | `GET /api/workspace/members`                                                                        |                                                                                                           |
| `member-state.ts`                | `manageWorkspaceAccess`             | `POST /api/workspace/members/change, /api/workspace/invitations/cancel, /api/workspace/invitations` | refusals returned in-band                                                                                 |
| `member-state.ts`                | `retryInvitationDelivery`           | `POST /api/workspace/invitations/retry`                                                             | refusals returned in-band                                                                                 |
| `person-directory-state.ts`      | `loadPersonDirectory`               | `POST /api/workspace/people`                                                                        |                                                                                                           |
| `preference-import-state.ts`     | `applyPreferenceImportField`        | `POST /api/workspace/preference-imports/apply`                                                      |                                                                                                           |
| `preference-import-state.ts`     | `loadPreferenceImports`             | `POST /api/workspace/preference-imports`                                                            |                                                                                                           |
| `preference-import-state.ts`     | `preparePreferenceImport`           | `POST /api/workspace/preference-imports/prepare`                                                    |                                                                                                           |
| `product-state-server.ts`        | `loadProductStateRequest`           | `GET /api/workspace/product-state`                                                                  |                                                                                                           |
| `product-state-server.ts`        | `persistProductState`               | `POST /api/workspace/product-state`                                                                 |                                                                                                           |
| `profile-api.ts`                 | `loadProfile`                       | `GET /api/account/profile`                                                                          |                                                                                                           |
| `profile-api.ts`                 | `saveProfile`                       | `POST /api/account/profile`                                                                         |                                                                                                           |
| `recurring-issue-state.ts`       | `deleteRecurringIssue`              | `POST /api/workspace/recurring-issues/delete`                                                       | adds `workspaceId`/`sessionId`                                                                            |
| `recurring-issue-state.ts`       | `loadRecurringIssues`               | `POST /api/workspace/recurring-issues/read`                                                         | adds `workspaceId`/`sessionId`                                                                            |
| `recurring-issue-state.ts`       | `saveRecurringIssue`                | `POST /api/workspace/recurring-issues/save`                                                         | adds `workspaceId`/`sessionId`                                                                            |
| `saved-view-functions.ts`        | `loadSavedViews`                    | `POST /api/workspace/views/read`                                                                    | re-serialized to the JSON text the server function returned                                               |
| `saved-view-functions.ts`        | `loadViewProjectQuery`              | `POST /api/workspace/views/projects`                                                                | re-serialized to the JSON text the server function returned                                               |
| `saved-view-functions.ts`        | `loadViewProjects`                  | `POST /api/workspace/views/projects`                                                                | re-serialized to the JSON text the server function returned                                               |
| `saved-view-functions.ts`        | `persistSavedView`                  | `POST /api/workspace/views`                                                                         |                                                                                                           |
| `security-state.ts`              | `loadWorkspaceSecurity`             | `GET /api/workspace/security`                                                                       |                                                                                                           |
| `security-state.ts`              | `mutateWorkspaceSecurity`           | `POST /api/workspace/security`                                                                      |                                                                                                           |
| `shared-inbox-functions.ts`      | `loadSharedInbox`                   | `POST /api/workspace/inbox`                                                                         | keeps the caller's `workspaceId`/`sessionId`                                                              |
| `shared-sla-api.ts`              | `loadSharedSlaPolicy`               | `POST /api/workspace/sla`                                                                           |                                                                                                           |
| `shared-sla-api.ts`              | `persistSharedSlaPolicy`            | `POST /api/workspace/sla/save`                                                                      |                                                                                                           |
| `shared-sla-api.ts`              | `reconcileSharedSlaGate`            | `POST /api/workspace/sla/reconcile`                                                                 |                                                                                                           |
| `team-member-state.ts`           | `addTeamMembers`                    | `POST /api/workspace/teams/{slug}/members`                                                          | refusals returned in-band                                                                                 |
| `team-member-state.ts`           | `loadTeamMembers`                   | `GET /api/workspace/teams/{slug}/members`                                                           |                                                                                                           |
| `team-resources-state.ts`        | `loadTeamResources`                 | `POST /api/workspace/team-resources/read`                                                           | re-serialized to the JSON text the server function returned                                               |
| `team-resources-state.ts`        | `persistTeamResources`              | `POST /api/workspace/team-resources`                                                                | re-serialized to the JSON text the server function returned                                               |
| `team-state.ts`                  | `createTeam`                        | `POST /api/workspace/teams`                                                                         | refusals returned in-band                                                                                 |
| `team-state.ts`                  | `deleteTeam`                        | `POST /api/workspace/teams/{slug}/archive`                                                          | refusals returned in-band                                                                                 |
| `team-state.ts`                  | `getTeam`                           | `GET /api/workspace/teams/{slug}`                                                                   |                                                                                                           |
| `team-state.ts`                  | `getTeamRouteState`                 | `GET /api/workspace/teams/{slug}/route-state`                                                       | **new Rust endpoint in 4a**                                                                               |
| `team-state.ts`                  | `joinTeam`                          | `POST /api/workspace/teams/{slug}/join`                                                             |                                                                                                           |
| `team-state.ts`                  | `leaveTeam`                         | `POST /api/workspace/teams/{slug}/leave`                                                            | refusals returned in-band                                                                                 |
| `team-state.ts`                  | `loadTeamDirectory`                 | `GET /api/workspace/team-directory`                                                                 |                                                                                                           |
| `team-state.ts`                  | `loadTeams`                         | `GET /api/workspace/teams`                                                                          | follows `cursor` pages and concatenates `items`                                                           |
| `team-state.ts`                  | `restoreTeam`                       | `POST /api/workspace/teams/{slug}/restore`                                                          | refusals returned in-band                                                                                 |
| `team-state.ts`                  | `updateTeam`                        | `POST /api/workspace/teams/{slug}`                                                                  | refusals returned in-band                                                                                 |
| `team-thread-summaries-state.ts` | `loadTeamThreadSummariesAccess`     | `GET /api/workspace/teams/{slug}/thread-summaries`                                                  | **new Rust endpoint in 4a**                                                                               |
| `template-application-state.ts`  | `instantiateTemplate`               | `POST /api/workspace/templates/apply`                                                               |                                                                                                           |
| `template-application-state.ts`  | `loadTemplateApplications`          | `POST /api/workspace/templates/applications`                                                        | adds `workspaceId`/`sessionId`                                                                            |
| `template-application-state.ts`  | `loadTemplateReferences`            | `POST /api/workspace/templates/references`                                                          | adds `workspaceId`/`sessionId`                                                                            |
| `template-state.ts`              | `deleteTemplate`                    | `POST /api/workspace/templates/delete`                                                              | adds `workspaceId`/`sessionId`                                                                            |
| `template-state.ts`              | `loadTemplates`                     | `POST /api/workspace/templates/read`                                                                | adds `workspaceId`/`sessionId`                                                                            |
| `template-state.ts`              | `saveTemplate`                      | `POST /api/workspace/templates/save`                                                                | adds `workspaceId`/`sessionId`                                                                            |
| `template-state.ts`              | `setDefaultTemplate`                | `POST /api/workspace/templates/default`                                                             | adds `workspaceId`/`sessionId`                                                                            |
| `workspace-join-state.ts`        | `acceptApprovedDomainWorkspace`     | `POST /api/workspace/join-domain`                                                                   |                                                                                                           |
| `workspace-join-state.ts`        | `acceptWorkspaceInviteLink`         | `POST /api/workspace/join-invite`                                                                   |                                                                                                           |
| `workspace-join-state.ts`        | `loadApprovedDomainWorkspace`       | `GET /api/workspace/approved-domain`                                                                |                                                                                                           |
| `workspace-join-state.ts`        | `loadWorkspaceInvite`               | `GET /api/workspace/invite-preview`                                                                 |                                                                                                           |

The six bootstrap reads that milestone 4a called out explicitly are
`getAuthState`, `loadFeatureAvailability`, `loadDefaultHome`,
`getTeamRouteState`, ChatGPT status (`GET /api/auth/chatgpt/status`, read with
`fetch` by the account settings) and `loadPromotedDesktopRelease`. Each one has
its own Rust endpoint and an HTTP acceptance test in
`rust/crates/forge-server/tests/acceptance/client_contracts_http.rs`.

## API routes (27 route files)

| Route file                                                                                                                                                                                             | Used by                                           | Rust                                                                                             |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `api/agent/$`                                                                                                                                                                                          | agent client (`fetch`, SSE)                       | `/api/agent`, `/api/agent/{*path}`                                                               |
| `api/auth/$`                                                                                                                                                                                           | auth client, login, account and security settings | `/api/auth/*` arms; 4a adds `chatgpt/status` and `revoke-other-sessions`; 4b adds `change-email` |
| `api/billing/polar/webhook`                                                                                                                                                                            | Polar (external)                                  | `/api/billing/polar/webhook`                                                                     |
| `api/calls/oauth/callback`                                                                                                                                                                             | meeting provider redirect                         | `/api/calls/oauth/callback`                                                                      |
| `api/desktop/updates/darwin/$arch`                                                                                                                                                                     | packaged desktop updater                          | not ported (desktop host, Tauri milestone)                                                       |
| `api/docs`                                                                                                                                                                                             | API key settings link                             | `/api/docs` alias added in 4a                                                                    |
| `api/files/$`, `api/files/uploads/$`, `api/files/uploads/index`                                                                                                                                        | file and upload clients                           | `/api/files/{*path}`                                                                             |
| `api/health/live`                                                                                                                                                                                      | probes                                            | `/api/health/live`                                                                               |
| `api/health/ready`                                                                                                                                                                                     | probes                                            | `/api/health/ready`; it answers 503 on purpose until readiness is qualified                      |
| `api/internal/issue-retention`, `api/internal/loops`, `api/internal/sla-jobs`                                                                                                                          | schedulers                                        | Rust arms of the same paths                                                                      |
| `api/internal/database-release-rehearsal`, `environment`, `observability-check`, `operations-check`, `operations-monitor`, `recovery-key-export`, `storage`, `desktop/releases` (+ `pause`, `promote`) | operators and cron, not the UI                    | not ported                                                                                       |
| `api/loops/webhooks/$loopId`                                                                                                                                                                           | loop providers                                    | `/api/loops/webhooks/{loop_id}`                                                                  |
| `api/openapi[.]json`                                                                                                                                                                                   | API docs                                          | `/api/openapi.json` alias added in 4a                                                            |
| `api/v1/$`                                                                                                                                                                                             | public API clients                                | `/api/v1/*`                                                                                      |

## Follow-ups

- `importCanonicalProjectState` (decided in 4b): dropped from the SPA, no Rust
  endpoint. Nothing in the UI calls it; the only reference was a test mock.
  Project import already reaches Rust through the legacy import execution
  calls (`/api/workspace/imports/*`). If a UI caller appears later, it needs a
  `projects.import@1` endpoint first. The Start function stays in
  `canonical-issue-state.start.ts` so the reference is unchanged.
- `POST /api/auth/change-email` (ported in 4b) follows Better Auth 1.6.26 as
  Forge configures it: the link goes to the new address with a
  `change-email-verification` token, and the account moves only when that link
  is opened. An address that already has an account gets the same
  `{status: true}` and no mail. `verify-email` also completes
  `change-email-confirmation` tokens. The legacy one-step token (no
  `requestType`) is refused: Forge's Better Auth never issued it. One
  deliberate difference: if the new address got an account between the request
  and the link, Better Auth fails with a 500 after creating a session; Rust
  refuses with `USER_ALREADY_EXISTS` and creates no session.
- The operator, cron and desktop-update routes listed as not ported above
  (milestone 4e).
- A few refusals are less specific than the Start reference, because Rust
  folds them into one status: `NoActiveWorkspace` is a 403 `FORBIDDEN`, so
  team actions say "You do not have access to this workspace." instead of
  "Choose a workspace before …". A session/workspace mismatch on loop writes
  also comes back as a rejected result instead of a thrown error.

## Standalone SPA (4b)

- `bun run --cwd apps/forge build:spa` builds `apps/forge/dist/spa` from
  `vite.spa.config.ts`: plain TanStack Router (file routes from `src/routes`,
  `api/` ignored, tree in `spa/routeTree.gen.ts`), React, Tailwind. No Start,
  Nitro or workflow plugin. `spa/server-boundary.ts` fails the build if Start,
  Nitro, workflow, database or provider SDKs, `*.start.ts`, `*.server.ts`,
  `src/db`, `src/routes/api` or the Start router reach the bundle.
- `bun run --cwd apps/forge dev:spa` serves it on `FORGE_SPA_PORT` (3200) and
  proxies `/api` (including streams) to `FORGE_RUST_BIND`, keeping the
  browser's Host and Origin.
- Rust trusts the SPA's origins from `FORGE_SPA_ORIGINS` for writes and auth
  callbacks. With `FORGE_SPA_DIR` it also serves the build itself: files from
  the build, `index.html` for page paths, 404 for `/api` and missing assets.
- `node scripts/spa-local-stack.mjs up|down` runs the SPA against Rust on a
  disposable loopback Postgres with the fixture agent runtime, for browser
  acceptance.
- The `typeof window` and SSR branches stay: the Start reference still
  prerenders its shell. In the SPA they are dead code.
