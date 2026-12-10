// Evaluate the owning operations/observability sources on a fixed case grid.
// Pure functions only: no database, network, credentials or real tokens.
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import * as monitor from '../apps/forge/src/application/operations/monitor.ts'
import { monitoredJobs } from '../apps/forge/src/application/operations/monitor-runner.ts'
import { inspectServiceConfiguration } from '../packages/environment/service-config.ts'
import { inspectFileStorage } from '../packages/environment/file-storage.ts'
import { handleEnvironmentCheck } from '../packages/environment/operator-check.ts'
import { STAGING } from '../packages/environment/staging-environment.ts'
import { PREVIEW } from '../packages/environment/preview-environment.ts'
import { emitTelemetry, withCorrelation, projectCorrelation, boundedErrorCode } from '../packages/telemetry/server.ts'
import { acceptanceEnvelope } from '../packages/telemetry/acceptance.ts'
import { healthCheckSchema, receiveOperatorAcceptance } from '../packages/telemetry/health-acceptance.ts'
import { assessServiceEvidence } from '../apps/forge/src/lib/service-objectives.ts'
import { assessAgentPolicyEvidence } from '../apps/forge/src/application/agents/agent-execution-policy.ts'
import { rehearsalSchema } from '../apps/forge/src/application/operations/database-release-rehearsal.ts'

const attempt = (run) => { try { return { ok: true, value: run() } } catch { return { ok: false } } }
const now = Date.parse('2026-10-29T21:00:00Z')

// Monitor policy.
const evaluate = []
const ages = [-6, 0, 1_800, 1_801, 3_600, 3_601, 7_200]
for (const job of ['agent.retention', 'workflow.health', 'calls.sync'])
  for (const age of ages) for (const failed of [null, -1, 1])
    evaluate.push({ now, jobs: [job], heartbeats: [{ key: job, completedAt: now - age * 1000, failedAt: failed === null ? null : now - age * 1000 + failed }], samples: [], requiredSignals: [] })
evaluate.push({ now, jobs: ['agent.retention', 'product.retention'], heartbeats: [], samples: [], requiredSignals: [] })
evaluate.push({ now, jobs: ['agent.retention'], heartbeats: [{ key: 'agent.retention', completedAt: null }], samples: [], requiredSignals: [] })
for (const key of ['event-age', 'outbox-age', 'lease-age', 'job-age', 'failed-upload-age', 'database-slots', 'account-journey', 'issue-journey', 'backlog'])
  for (const value of [0, 0.5, 0.8, 1, 30, 31, 60, 61, 300, 301, 3_600, 3_601, -1, null])
    for (const observed of [0, -120_000, -120_001, 5_000, 5_001])
      evaluate.push({ now, jobs: [], heartbeats: [], requiredSignals: [key], samples: [{ key, value, observedAt: now + observed, since: now - 1_000, highSince: key === 'backlog' ? now - 300_000 : null }] })
for (const high of [null, now - 299_999, now - 300_000, now - 300_001])
  evaluate.push({ now, jobs: [], heartbeats: [], requiredSignals: ['backlog'], samples: [{ key: 'backlog', value: 0.9, observedAt: now, since: high, highSince: high }] })
evaluate.push({ now: now + 0.75, jobs: ['agent.retention'], heartbeats: [{ key: 'agent.retention', completedAt: now - 3_601_234 }], samples: [], requiredSignals: ['event-age'] })
const monitorCases = evaluate.map((input) => ({ input, output: monitor.evaluateMonitor(input) }))

const envelopes = []
for (const { output } of monitorCases.slice(0, 40)) for (const finding of output)
  for (const environment of ['development', 'staging', 'production', 'preview'])
    for (const revision of [undefined, 'a'.repeat(40), 'A'.repeat(40), 'short'])
      envelopes.push({ finding, environment, revision: revision ?? null, output: attempt(() => monitor.alertEnvelope(finding, environment, revision)) })
envelopes.push({ finding: { code: 'READINESS_FAILED', signal: 'SCHEMA_NOT_READY', severity: 'page', since: Math.floor(now / 3_600_000) * 3_600_000, value: null, threshold: null }, environment: 'staging', revision: null, output: attempt(() => monitor.alertEnvelope({ code: 'READINESS_FAILED', signal: 'SCHEMA_NOT_READY', severity: 'page', since: Math.floor(now / 3_600_000) * 3_600_000, value: null, threshold: null }, 'staging')) })

const token = 'x'.repeat(43)
const destinations = []
for (const url of ['https://alerts.test/hook', 'https://alerts.test/', 'https://user:secret@alerts.test', 'https://alerts.test/?secret=1', 'https://alerts.test/?', 'https://alerts.test/#x', 'http://alerts.test/', 'http://127.0.0.1:9/a', 'http://localhost/a', 'http://[::1]/a', 'https://127.0.0.1/a', 'not a url', undefined])
  for (const patch of [{}, { FORGE_ENVIRONMENT: 'development' }, { FORGE_ENVIRONMENT: 'development', NODE_ENV: 'production' }, { FORGE_ENVIRONMENT: 'development', VERCEL: '1' }, { FORGE_OPERATIONS_WEBHOOK_TOKEN: 'short' }, { FORGE_OPERATIONS_WEBHOOK_TOKEN: 'x'.repeat(256) }, { FORGE_OPERATIONS_WEBHOOK_TOKEN: 'x'.repeat(257) }, { FORGE_OPERATIONS_WEBHOOK_TOKEN: 'x'.repeat(42) + '.' }]) {
    const env = { FORGE_OPERATIONS_WEBHOOK_TOKEN: token, ...patch, ...(url === undefined ? {} : { FORGE_OPERATIONS_WEBHOOK_URL: url }) }
    destinations.push({ env, valid: attempt(() => monitor.monitorDestination(env).href).ok })
  }
const jobs = [undefined, '', ',', 'agent.retention', 'agent.retention,agent.retention,calls.sync', 'agent.retention,unknown', 'issues.retention,,workflow.health', 'inbox.delivery,agent.retention'].map((value) => {
  const env = value === undefined ? {} : { FORGE_MONITORED_JOBS: value }
  return { env, output: attempt(() => monitoredJobs(env)) }
})
const environments = [{}, { VERCEL_ENV: 'preview' }, { VERCEL_ENV: 'production' }, { NODE_ENV: 'production' }, { FORGE_ENVIRONMENT: '' }, { FORGE_ENVIRONMENT: 'qa', VERCEL_ENV: 'preview' }].map((env) => ({ env, output: monitor.monitorEnvironment(env) }))

// Service configuration.
const secret = 'valid-test-secret-' + 'a'.repeat(32)
const core = { FORGE_ENVIRONMENT: 'production', BLOB_STORE_ID: 'store_fixture', BLOB_READ_WRITE_TOKEN: 'vercel_blob_rw_fixture_private', DATABASE_URL: 'postgresql://operator:private-db-password@db.example.test/forge', BETTER_AUTH_URL: 'https://app.example.test', BETTER_AUTH_SECRET: secret, RESEND_API_KEY: 'private-mail-key', RESEND_FROM_EMAIL: 'Forge <mail@example.test>', FORGE_FEATURE_AGENT_UI: 'false', FORGE_CALLS_ENABLED: 'false', FORGE_DESKTOP_RELEASE_ENABLED: 'false' }
const kek = Buffer.alloc(32, 17).toString('base64')
const agent = { ...core, FORGE_FEATURE_AGENT_UI: 'true', EVE_AGENT_RUNTIME_URL: 'https://runtime.example.test', FORGE_AGENT_CHANNEL_SECRET: secret, FORGE_AGENT_CAPABILITY_SECRET: secret, FORGE_AGENT_MODEL_ACCESS_SECRET: secret, FORGE_AGENT_LOCAL_INGEST_SECRET: secret, FORGE_MODEL_CREDENTIAL_KEK: kek }
const runtime = { FORGE_ENVIRONMENT: 'production', FORGE_APP_ORIGIN: 'https://app.example.test', FORGE_AGENT_CHANNEL_SECRET: secret }
const related = JSON.stringify([{ project: { id: PREVIEW.runtimeProjectId }, preview: { branch: 'peer-branch.vercel.app' } }])
const patches = [{}, { FORGE_ENVIRONMENT: 'development' }, { FORGE_ENVIRONMENT: 'development', NODE_ENV: 'production' }, { FORGE_ENVIRONMENT: 'qa' }, { FORGE_ENVIRONMENT: undefined, VERCEL_ENV: 'preview', VERCEL_URL: 'preview-x.vercel.app', BETTER_AUTH_URL: '' },
  { FORGE_SLA_JOBS_ENABLED: 'true' }, { FORGE_SLA_JOBS_ENABLED: 'true', CRON_SECRET: secret, FORGE_SLA_SCHEDULER_DRIVER: 'cron' }, { FORGE_SLA_JOBS_ENABLED: 'invalid' }, { FORGE_LOOPS_ENABLED: 'true', CRON_SECRET: 'example-' + 'a'.repeat(40) }, { FORGE_LOOPS_ENABLED: 'true', CRON_SECRET: secret, FORGE_LOOP_WEBHOOK_SECRET: secret, FORGE_LOOP_SCHEDULER_DRIVER: '' },
  { FORGE_ISSUE_RETENTION_ENABLED: 'true' }, { FORGE_INBOX_DELIVERY_ENABLED: 'true' }, { FORGE_INBOX_DELIVERY_ENABLED: 'true', FORGE_INBOX_DELIVERY_SECRET: secret }, { FORGE_CYCLE_ROLLOVER_JOBS_ENABLED: 'true' }, { FORGE_CYCLE_ROLLOVER_JOBS_ENABLED: 'true', FORGE_SLA_JOBS_ENABLED: 'true' }, { FORGE_OPERATIONS_MONITOR_ENABLED: 'true', FORGE_OPERATIONS_WEBHOOK_URL: 'https://alerts.test/hooks/x', FORGE_OPERATIONS_WEBHOOK_TOKEN: secret, CRON_SECRET: secret, FORGE_MONITORED_JOBS: 'inbox.delivery' }, { FORGE_OPERATIONS_MONITOR_ENABLED: 'true' }, { FORGE_OPERATIONS_MONITOR_ENABLED: 'true', FORGE_OPERATIONS_WEBHOOK_URL: 'https://alerts.test/hooks/x', FORGE_OPERATIONS_WEBHOOK_TOKEN: secret, CRON_SECRET: secret, FORGE_MONITORED_JOBS: 'calls.sync,bad', FORGE_MONITOR_OUTBOX: 'yes' }, { FORGE_OPERATIONS_MONITOR_ENABLED: 'true', FORGE_OPERATIONS_WEBHOOK_URL: 'https://alerts.test/hooks/x?x=1', FORGE_OPERATIONS_WEBHOOK_TOKEN: secret, CRON_SECRET: secret, FORGE_MONITORED_JOBS: '' },
  { FORGE_CALLS_ENABLED: 'true', FORGE_CALLS_PROVIDERS: 'zoom', FORGE_ZOOM_CLIENT_ID: 'sensitive-client-id', OPENAI_API_KEY: 'k', FORGE_MODEL_CREDENTIAL_KEK: 'private-invalid-key' }, { FORGE_CALLS_ENABLED: undefined, FORGE_GOOGLE_MEET_CLIENT_SECRET: 's' }, { FORGE_CALLS_ENABLED: 'true', FORGE_CALLS_PROVIDERS: 'zoom,unknown' }, { FORGE_CALLS_ENABLED: 'true', FORGE_CALLS_PROVIDERS: ' , ' },
  { FORGE_DESKTOP_RELEASE_ENABLED: 'true' }, { FORGE_DESKTOP_RELEASE_ENABLED: 'true', FORGE_DESKTOP_DOWNLOAD_ORIGIN: 'https://downloads.example.test', FORGE_DESKTOP_RELEASE_API_SECRET: secret },
  { FORGE_BILLING_ENABLED: 'true' }, { FORGE_BILLING_WEBHOOKS_ENABLED: 'true', POLAR_ENVIRONMENT: 'sandbox', POLAR_WEBHOOK_SECRET: 's' }, { FORGE_BILLING_ENABLED: 'true', POLAR_ENVIRONMENT: 'production', POLAR_WEBHOOK_SECRET: 's', POLAR_ACCESS_TOKEN: 't', POLAR_STARTER_EUR_PRODUCT_ID: '0d79d64a-419b-490a-ad9f-271a6fce1fc5', POLAR_STARTER_USD_PRODUCT_ID: 'NOT', POLAR_PLUS_EUR_PRODUCT_ID: '0D79D64A-419B-490A-AD9F-271A6FCE1FC5', POLAR_PLUS_USD_PRODUCT_ID: '0d79d64a-419b-990a-ad9f-271a6fce1fc5' },
  { RESEND_FROM_EMAIL: 'not-an-address' }, { FORGE_ENVIRONMENT: 'staging', FORGE_EXTERNAL_INTEGRATIONS: 'sandbox', RESEND_API_KEY: ' ' }, { DATABASE_URL: 'mysql://db/forge' }, { DATABASE_URL: 'postgresql://db.example.test/' }, { BETTER_AUTH_URL: 'https://app.example.test/path' }, { BETTER_AUTH_URL: 'https://localhost' }, { BETTER_AUTH_URL: 'http://app.example.test' }, { BETTER_AUTH_SECRET: 'replace-with-' + 'a'.repeat(40) }, { BETTER_AUTH_SECRET: ' '.repeat(10) + 'a'.repeat(30) },
  { FORGE_FEATURE_ROLLOUTS: '{' }, { FORGE_FEATURE_ROLLOUTS: '{}' }, { AGENT_FAKE_RUNTIME_ENABLED: 'true' }, { EVE_EVAL_FIXTURE_MODE: 'maybe' }, { BLOB_STORE_ID: 'store_other' }, { BLOB_READ_WRITE_TOKEN: '' }, { FORGE_AGENT_BLOB_ADAPTER: 'local' }, { FORGE_AGENT_BLOB_ADAPTER: 's3' }]
const agentPatches = [{}, { FORGE_FEATURE_AGENT_EVE_RUNTIME: 'off' }, { FORGE_FEATURE_AGENT_EVE_RUNTIME: 'maybe' }, { AGENT_FAKE_RUNTIME_ENABLED: 'true', FORGE_ENVIRONMENT: 'development' }, { FORGE_FEATURE_AGENT_CODEX_LOCAL: ' No ' }, { FORGE_FEATURE_AGENT_MODEL_CONNECTIONS: '0', FORGE_MODEL_CREDENTIAL_KEK: '' }, { FORGE_MODEL_CREDENTIAL_KEK: 'A'.repeat(43) + '=' }, { FORGE_AGENT_ARTIFACT_SECRET: 'short' }, { EVE_AGENT_RUNTIME_URL: undefined, FORGE_RESOURCE_PROFILE: 'preview', VERCEL_ENV: 'preview', VERCEL_PROJECT_ID: PREVIEW.webProjectId, VERCEL_RELATED_PROJECTS: related }, { EVE_AGENT_RUNTIME_URL: 'https://runtime.example.test', FORGE_RESOURCE_PROFILE: 'preview', VERCEL_ENV: 'preview', VERCEL_PROJECT_ID: PREVIEW.webProjectId }]
const runtimePatches = [{}, { FORGE_APP_ORIGIN: 'http://app.example.test' }, { FORGE_ENVIRONMENT: 'development', FORGE_APP_ORIGIN: 'http://localhost:3000' }, { FORGE_AGENT_CHANNEL_SECRET: 'short' }, { EVE_EVAL_FIXTURE_MODE: 'true', FORGE_APP_ORIGIN: undefined, FORGE_AGENT_CHANNEL_SECRET: undefined }, { FORGE_APP_ORIGIN: undefined, FORGE_RESOURCE_PROFILE: 'preview', VERCEL_ENV: 'preview', VERCEL_PROJECT_ID: PREVIEW.runtimeProjectId, VERCEL_RELATED_PROJECTS: JSON.stringify([{ project: { id: PREVIEW.webProjectId }, preview: { branch: 'web-branch.vercel.app' } }]) }]
const clean = (env) => Object.fromEntries(Object.entries(env).filter(([, v]) => v !== undefined))
const config = []
for (const patch of patches) config.push({ env: clean({ ...core, ...patch }), service: 'app', options: {} })
for (const patch of agentPatches) config.push({ env: clean({ ...agent, ...patch }), service: 'app', options: {} })
for (const patch of runtimePatches) config.push({ env: clean({ ...runtime, ...patch }), service: 'runtime', options: {} })
for (const job of [undefined, 'calls-sync', 'agent-retention', 'product-retention', 'workflow-health'])
  for (const patch of [{}, { FORGE_DESKTOP_RELEASE_ENABLED: 'true', R2_ACCOUNT_ID: 'bad id!' }, { FORGE_DESKTOP_RELEASE_ENABLED: 'true', R2_ENDPOINT: 'https://r2.example.test/path', R2_ACCESS_KEY_ID: 'a', R2_SECRET_ACCESS_KEY: 'b', R2_DESKTOP_RELEASE_BUCKET: 'c' }])
    config.push({ env: clean({ ...core, ...patch }), service: 'jobs', options: job ? { job } : {} })
for (const operation of [undefined, 'package', 'prepare', 'upload', 'promote', 'pause'])
  for (const patch of [{}, { FORGE_ENVIRONMENT: 'development' }, { FORGE_ENVIRONMENT: 'development', APPLE_ID: 'x', FORGE_DESKTOP_APP_ORIGIN: 'https://app.example.test', FORGE_DESKTOP_UPDATE_BASE_URL: 'https://updates.example.test/forge' }, { FORGE_RELEASE_API_ORIGIN: 'https://release.example.test', FORGE_DESKTOP_RELEASE_API_SECRET: secret, FORGE_DESKTOP_DOWNLOAD_ORIGIN: 'https://downloads.example.test', R2_ACCOUNT_ID: 'acct-1' }])
    config.push({ env: clean({ FORGE_ENVIRONMENT: 'production', ...patch }), service: 'release', options: operation ? { operation } : {} })
for (const item of config) item.output = inspectServiceConfiguration(item.env, item.service, item.options)
const storage = [{}, { NODE_ENV: 'production' }, { VERCEL_ENV: 'preview', BLOB_STORE_ID: 'store_abc', BLOB_READ_WRITE_TOKEN: 'vercel_blob_rw_abc_x' }, { FORGE_AGENT_BLOB_ADAPTER: 'vercel-private', BLOB_STORE_ID: 'store_', BLOB_READ_WRITE_TOKEN: 'a_b_c' }, { FORGE_AGENT_BLOB_ADAPTER: 'vercel-private', BLOB_READ_WRITE_TOKEN: 'a_b_c' }, { FORGE_ENVIRONMENT: 'development', FORGE_AGENT_BLOB_ADAPTER: 'local' }].map((env) => ({ env, output: inspectFileStorage(env) }))

// Operator probe authority.
const probeToken = 'a'.repeat(43)
const digest = createHash('sha256').update(probeToken).digest('hex')
const probes = []
for (const authorization of [undefined, `Bearer ${probeToken}`, `Bearer ${'c'.repeat(43)}`, `Bearer ${probeToken}x`, `bearer ${probeToken}`, `Bearer ${probeToken}, Bearer ${probeToken}`])
  for (const challenge of [undefined, 'b'.repeat(32), 'select secrets', 'B'.repeat(32)])
    for (const configuration of [{}, { tokenSha256: digest, expiresAt: '2026-10-30T00:00:00Z' }, { tokenSha256: digest, expiresAt: 'invalid' }, { tokenSha256: digest, expiresAt: '2026-10-29T21:00:00.000Z' }, { tokenSha256: digest.toUpperCase(), expiresAt: '2026-10-30' }, { tokenSha256: 'invalid', expiresAt: '2026-10-30T00:00:00Z' }]) {
      const headers = {}
      if (authorization) headers.authorization = authorization
      if (challenge) headers['x-environment-check-challenge'] = challenge
      const response = await handleEnvironmentCheck(new Request('https://forge.test/api/internal/environment', { headers }), configuration, async (value) => ({ challenge: value }), now)
      probes.push({ authorization: authorization ?? null, challenge: challenge ?? null, configuration, status: response.status, body: await response.text() })
    }
const dates = ['2026-10-29', '2026-10-29T21:00:00Z', '2026-10-29T21:00:00.123Z', '2026-10-29T21:00:00.123456Z', '2026-10-29T21:00:00+02:00', '2026-10-29T21:00Z', '2026-02-30T00:00:00Z', '2026-13-01', '+002026-10-29T21:00:00Z', '2026', '2026-10', 'invalid', '', '2026-10-29T24:00:00Z', '2026-10-29T24:00:01Z', '2026-10-29T21:00:00.Z'].map((value) => ({ value, output: Number.isNaN(Date.parse(value)) ? null : Date.parse(value) }))
// Local-time forms are excluded from the grid; deployments run with TZ=UTC.

// Telemetry projection.
const telemetry = []
const saved = process.env
const ids = { a: '11111111-1111-4111-8111-111111111111', b: '22222222-2222-4222-8222-222222222222', c: '33333333-3333-4333-8333-333333333333' }
const info = console.info
try {
  for (const env of [{}, { VERCEL_DEPLOYMENT_ID: 'dpl_Abc123', FORGE_SOURCE_REVISION: 'A'.repeat(40) }, { VERCEL_DEPLOYMENT_ID: 'dpl_bad-id', VERCEL_GIT_COMMIT_SHA: 'b'.repeat(40) }])
    for (const [event, operation] of [['operation.completed', 'jobs.run'], ['request.failed', 'runtime.callback'], ['unknown', 'http'], ['job.health', 'unknown']])
      for (const [current, data] of [[{}, {}], [{ requestId: ids.a }, { durationMs: 12.5, status: 200, count: -1, failures: Number.MAX_SAFE_INTEGER + 2 }], [{ correlationId: 'bad', jobId: ids.b }, { runId: ids.c, errorCode: 'NOT_A_CODE', outcome: 'succeeded' }], [{ businessRunId: ids.b, commandId: ids.a }, { correlationId: ids.c, errorCode: 'TIMEOUT', outcome: 'other', costMicros: 0.1 }]]) {
        process.env = env
        let line = null
        console.info = (value) => { line = value }
        withCorrelation(current, () => emitTelemetry(event, operation, data))
        const record = line === null ? null : JSON.parse(line)
        if (record) delete record.timestamp
        // withCorrelation always assigns a correlation ID; only fixed IDs are comparable.
        if (record && !Object.values(ids).includes(record.correlationId)) record.correlationId = '<generated>'
        telemetry.push({ env, event, operation, current, data, record })
      }
} finally { process.env = saved; console.info = info }
const projections = [{}, { correlationId: ids.a, requestId: 'nope', runId: ids.b.toUpperCase(), extra: ids.c }].map((input) => ({ input, output: projectCorrelation(input) }))
const errorCodes = [[undefined, undefined], ['TIMEOUT', undefined], ['nope', undefined], ['nope', 'COMMAND_REJECTED'], ['nope', 'nope']].map(([value, fallback]) => ({ value: value ?? null, fallback: fallback ?? null, output: boundedErrorCode(value, fallback) }))

// Acceptance contracts.
const envelopesInput = [null, [], {}, { correlationId: ids.a, requestId: ids.b, commandId: ids.c, runId: ids.a }, { runId: ids.a, commandId: ids.c, requestId: ids.b, correlationId: ids.a }, { correlationId: ids.a, requestId: ids.b, commandId: ids.c, runId: 'x' }, { correlationId: ids.a, requestId: ids.b, commandId: ids.c, runId: ids.a, jobId: ids.b }]
const acceptance = envelopesInput.map((input) => ({ input, output: attempt(() => acceptanceEnvelope(input)) }))
const schemas = [undefined, 'for30_' + 'a'.repeat(32), 'for30_' + 'A'.repeat(32), 'for30_x', 'public'].map((value) => ({ value: value ?? null, output: attempt(() => healthCheckSchema(value === undefined ? {} : { FORGE_OPERATIONS_CHECK_SCHEMA: value })) }))
const inboxEnv = { FORGE_ENVIRONMENT: 'staging', VERCEL_PROJECT_ID: STAGING.runtimeProjectId, FORGE_SOURCE_REVISION: 'a'.repeat(40), VERCEL_DEPLOYMENT_ID: 'dpl_fixture', FORGE_OPERATIONS_CHECK_TOKEN_SHA256: digest, FORGE_OPERATIONS_CHECK_EXPIRES_AT: new Date(now + 60_000).toISOString() }
const alert = monitor.alertEnvelope({ code: 'SWEEP_STALE', signal: 'agent.retention', severity: 'page', since: now - 3_601_000, value: 3_601, threshold: 3_600 }, 'staging', 'a'.repeat(40))
const inbox = []
for (const [label, body, patch] of [['valid', alert, {}], ['extra', { ...alert, privateBody: 'PRIVATE-FIXTURE' }, {}], ['warning', { ...alert, severity: 'warning' }, {}], ['runbook', { ...alert, runbookUrl: monitor.RUNBOOK_URL }, {}], ['large', { ...alert, pad: 'x'.repeat(2_100) }, {}], ['revision', alert, { FORGE_SOURCE_REVISION: 'b'.repeat(40) }], ['production', alert, { FORGE_ENVIRONMENT: 'production' }], ['web-project', alert, { VERCEL_PROJECT_ID: STAGING.webProjectId }], ['long-lived', alert, { FORGE_OPERATIONS_CHECK_EXPIRES_AT: new Date(now + 7_200_001).toISOString() }], ['null', null, {}]]) {
  const logged = []
  console.info = (value) => logged.push(value)
  try {
    const response = await receiveOperatorAcceptance(new Request('https://runtime.test/internal/operations-inbox', { method: 'POST', headers: { authorization: `Bearer ${probeToken}`, 'x-environment-check-challenge': 'c'.repeat(32) }, body: JSON.stringify(body) }), { ...inboxEnv, ...patch }, now)
    inbox.push({ label, body: JSON.stringify(body), env: { ...inboxEnv, ...patch }, status: response.status, response: await response.text(), logged })
  } finally { console.info = info }
}
const runs = ['8f14e45f-ceea-467a-9575-6c3b2b1f7a11', '8F14E45F-CEEA-467A-9575-6C3B2B1F7A11', '8f14e45f-ceea-167a-9575-6c3b2b1f7a11', 'public;DROP SCHEMA public'].map((value) => ({ value, output: attempt(() => rehearsalSchema(value)) }))

// Offline evidence assessments.
const artifact = { reference: 'fixture-artifact.json', sha256: 'a'.repeat(64) }
const candidate = { sourceRevision: 'b'.repeat(40), environment: { name: 'isolated-test-fixture', webDeploymentId: 'fixture-web', runtimeDeploymentId: 'fixture-runtime', databaseIdentity: 'fixture-project/branch/database', schemaFingerprint: 'c'.repeat(64), storageIdentity: 'fixture-private-store', configuration: artifact, regions: { web: 'iad1', runtime: 'iad1', database: 'eu-west-2', objects: 'London' } } }
const workload = { workspaces: 100, accounts: 1000, teams: 500, issues: 100000, comments: 1000000, documents: 10000, fileBytes: 100000000000, concurrentClients: 100, requestsPerSecond: 50, readPercent: 80, agentTurns: 20, uploads: 4, importExportJobs: 2, notificationsPerMinute: 100, syncJobs: 2, retentionSweeps: 1 }
const common = { ...structuredClone(candidate), objectiveVersion: 1, workloadId: 'launch-v1', operator: 'synthetic QA fixture', startedAt: '2026-10-29T10:00:00Z', endedAt: '2026-10-29T11:15:00Z', rawMeasurements: artifact, exclusions: artifact, workload: { manifest: artifact, runnerRevision: 'd'.repeat(40), dimensions: { ...workload } } }
const load = () => structuredClone({ ...common, kind: 'load', steadySeconds: 3600, warmupSeconds: 600, burstSeconds: 300, burstRequestsPerSecond: 100, achievedRequestsPerSecond: 50, droppedIterations: 0, latency: ['Paris', 'Virginia'].flatMap((clientRegion) => ['issue-list', 'issue-create', 'issue-update', 'issue-comment'].map((operation) => ({ clientRegion, operation, samples: 1000, p95Ms: operation === 'issue-list' ? 500 : 1000 }))), notificationSamples: 6000, notificationMaxSeconds: 60, failureExercises: artifact })
const availability = () => structuredClone({ ...common, kind: 'availability', endedAt: '2026-11-05T10:00:00Z', operations: Object.fromEntries(['auth-session', 'issue-list', 'issue-get', 'issue-create', 'issue-update', 'issue-comment', 'workspace-team-read'].map((o) => [o, { attempts: 10000, failures: 50 }])) })
const recovery = () => structuredClone({ ...common, kind: 'recovery', endedAt: '2026-10-29T14:00:00Z', incidentStartedAt: '2026-10-29T10:00:00Z', validatedServiceRestoredAt: '2026-10-29T14:00:00Z', dataLossSeconds: { database: 3600, objects: 3600, deletionJournal: 0 }, reconciliation: artifact })
const mutate = (make, edit) => { const value = make(); edit(value); return value }
const evidence = [load(), availability(), recovery(), null, [], {}, { kind: 'load' }, { kind: 'nope' }, { kind: 'availability', objectiveVersion: 2, extra: 1, startedAt: 'x', sourceRevision: 5, operator: ' ', operations: { 'auth-session': { attempts: 0, failures: -1 } } },
  mutate(load, (v) => { delete v.workload }), mutate(load, (v) => { delete v.environment }), mutate(load, (v) => { v.sourceRevision = 'e'.repeat(40) }), mutate(load, (v) => { v.environment.name = ' isolated-test-fixture ' }), mutate(load, (v) => { v.environment.regions.web = 'fra1' }), mutate(load, (v) => { v.environment.configuration.reference = 'other' }),
  mutate(load, (v) => { v.endedAt = v.startedAt }), mutate(load, (v) => { v.workload.dimensions.teams = 501 }), mutate(load, (v) => { v.workload.dimensions.teams = 1.5 }), mutate(load, (v) => { v.workload.dimensions.extra = 1 }), mutate(load, (v) => { v.warmupSeconds = 599 }), mutate(load, (v) => { v.endedAt = '2026-10-29T11:14:59.999Z' }), mutate(load, (v) => { v.burstRequestsPerSecond = 99 }),
  mutate(load, (v) => { v.latency.pop() }), mutate(load, (v) => { v.latency.push({ ...v.latency[0] }) }), mutate(load, (v) => { v.latency[0].samples = 999 }), mutate(load, (v) => { v.latency[0].clientRegion = 'Tokyo'; v.latency[1].extra = true }),
  mutate(load, (v) => { v.droppedIterations = 1 }), mutate(load, (v) => { v.achievedRequestsPerSecond = 49.9 }), mutate(load, (v) => { v.latency[0].p95Ms = 500.1; v.latency[1].p95Ms = 1000.1 }), mutate(load, (v) => { v.notificationMaxSeconds = 61 }), mutate(load, (v) => { v.notificationSamples = 0 }),
  mutate(availability, (v) => { v.endedAt = '2026-11-05T10:00:00.001Z' }), mutate(availability, (v) => { v.operations['issue-get'].failures = 51 }), mutate(availability, (v) => { v.operations['issue-get'].failures = 10001 }), mutate(availability, (v) => { v.operations['issue-get'].attempts = 'x' }), mutate(availability, (v) => { v.operations['issue-get'].attempts = 2 ** 53 }),
  mutate(recovery, (v) => { v.incidentStartedAt = '2026-10-29T09:59:59Z' }), mutate(recovery, (v) => { v.validatedServiceRestoredAt = '2026-10-29T14:00:01Z' }), mutate(recovery, (v) => { v.dataLossSeconds.objects = 3601 }), mutate(recovery, (v) => { v.endedAt = '2026-10-29T15:00:00Z'; v.validatedServiceRestoredAt = '2026-10-29T14:00:00.001Z' }), mutate(recovery, (v) => { v.startedAt = '2026-02-30T10:00:00Z' }), mutate(recovery, (v) => { v.dataLossSeconds = [] })]
const objectives = evidence.map((input) => ({ input, candidate, output: assessServiceEvidence(input, candidate) }))
objectives.push({ input: load(), candidate: {}, output: assessServiceEvidence(load(), {}) })
objectives.push({ input: load(), candidate: { ...candidate, extra: 1 }, output: assessServiceEvidence(load(), { ...candidate, extra: 1 }) })

const policyCandidate = { sourceRevision: 'a'.repeat(40), environment: { name: 'fixture', webDeploymentId: 'web', runtimeDeploymentId: 'runtime' }, provider: 'openai', modelId: 'gpt-fixture', billingMode: 'pay-as-you-go', executionKind: 'forge-native', locality: 'server-capable' }
const checks = ['current-authorization', 'capability-scopes-and-write-approvals', 'provider-credentials-and-revocation', 'provider-release', 'original-deadline-and-token-bounds', 'disconnect-reconnect-single-owner', 'cancel-and-unknown-outcome-reconciliation'].map((name) => ({ name, result: 'passed', artifact }))
const enabled = () => structuredClone({ ...policyCandidate, policyVersion: 1, enabled: true, kind: 'deployed', operator: 'qa', observedAt: '2026-10-29T10:00:00Z', configuration: artifact, executionOwner: 'durable-runtime', limits: { runWallClockMs: 900000, maxInputTokens: 200000, maxOutputTokens: 50000 }, codeEnabled: false, sandbox: 'disabled', pricing: { status: 'unknown' }, checks })
const policies = [enabled(), { ...policyCandidate, policyVersion: 1, enabled: false, reason: 'not yet' }, null, mutate(enabled, (v) => { v.kind = 'fixture' }), mutate(enabled, (v) => { v.billingMode = 'forge-managed' }), mutate(enabled, (v) => { v.codeEnabled = true }), mutate(enabled, (v) => { v.checks.push(v.checks[0]); v.checks[1].result = 'failed' }), mutate(enabled, (v) => { v.modelId = 'other' }), mutate(enabled, (v) => { v.limits.maxInputTokens = 200001 })]
  .map((input) => ({ input, candidate: policyCandidate, output: assessAgentPolicyEvidence(input, policyCandidate) }))

// Offline CLIs: the real scripts over temporary files; paths never reach output.
function runCli(script, files, args) {
  const directory = mkdtempSync(join(tmpdir(), 'forge-operations-cli-'))
  try {
    for (const [name, text] of Object.entries(files)) writeFileSync(join(directory, name), text)
    const result = spawnSync('bun', [new URL(`../apps/forge/scripts/${script}`, import.meta.url).pathname, ...args.map((name) => join(directory, name))], { encoding: 'utf8', env: { PATH: process.env.PATH, HOME: process.env.HOME } })
    const lines = (text) => text.split('\n').filter(Boolean)
    return { files, args, stdout: lines(result.stdout), stderr: lines(result.stderr), status: result.status }
  } finally { rmSync(directory, { recursive: true, force: true }) }
}
const text = (value) => JSON.stringify(value)
const evidenceFiles = { 'candidate.json': text(candidate), 'load.json': text(load()), 'availability.json': text(availability()), 'recovery.json': text(recovery()), 'empty.json': text({}), 'broken.json': '{', 'numeric.json': text({ ...load(), kind: 5 }), 'list.json': text({ ...load(), kind: ['load', null] }), 'incomplete.json': text(mutate(load, (v) => { delete v.workload })), 'array.json': '[]' }
const objectiveCli = [
  ['candidate.json', 'load.json', 'availability.json', 'recovery.json'], ['candidate.json', 'load.json', 'availability.json'], [], ['candidate.json', 'load.json', 'availability.json', 'load.json'],
  ['empty.json', 'load.json', 'availability.json', 'recovery.json'], ['candidate.json', 'load.json', 'broken.json', 'recovery.json'], ['candidate.json', 'load.json', 'availability.json', 'missing.json'],
  ['candidate.json', 'incomplete.json', 'availability.json', 'recovery.json'], ['candidate.json', 'numeric.json', 'availability.json', 'recovery.json'], ['candidate.json', 'list.json', 'array.json', 'recovery.json'],
].map((args) => runCli('check-service-objectives.ts', evidenceFiles, args))
const policyFiles = { 'candidate.json': text(policyCandidate), 'enabled.json': text(enabled()), 'disabled.json': text({ ...policyCandidate, policyVersion: 1, enabled: false, reason: 'not yet' }), 'other.json': text(mutate(enabled, (v) => { v.modelId = 'other' })), 'empty.json': text({}), 'broken.json': '{' }
const policyCli = [['candidate.json', 'enabled.json'], ['candidate.json', 'disabled.json'], ['candidate.json', 'other.json'], ['candidate.json'], ['candidate.json', 'enabled.json', 'enabled.json'], ['empty.json', 'enabled.json'], ['candidate.json', 'broken.json'], ['candidate.json', 'missing.json']]
  .map((args) => runCli('check-agent-policy.ts', policyFiles, args))

const fixtures = { now, monitor: { evaluate: monitorCases, envelopes, destinations, jobs, environments }, config, storage, probes, dates, telemetry, projections, errorCodes, acceptance, schemas, inbox, runs, objectives, policies, cli: { objectives: objectiveCli, policies: policyCli } }
const path = new URL('../rust/crates/forge-core/data/operations-reference.json', import.meta.url)
const output = JSON.stringify(fixtures, null, 1) + '\n'
if (process.argv.includes('--check')) { if (readFileSync(path, 'utf8') !== output) throw Error('Operations reference changed') } else writeFileSync(path, output)
console.log(`Operations reference: ${monitorCases.length} monitor, ${envelopes.length} envelope, ${config.length} configuration, ${probes.length} probe, ${telemetry.length} telemetry, ${objectives.length} objective, ${policies.length} policy and ${objectiveCli.length + policyCli.length} CLI source cases`)
