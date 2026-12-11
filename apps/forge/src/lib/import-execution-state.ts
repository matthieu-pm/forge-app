import { createServerFn } from "@tanstack/react-start"
import {
  importChoiceSchema,
  importCutoverSchema,
  importFileRequestSchema,
  importIdentitySchema,
  importRequestSchema,
} from "./import-execution-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

async function context(data: { workspaceId: string; sessionId: string }) {
  const [{ getRequest, setResponseHeader }, { requireSessionActor }, service] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/imports/imports.server"),
    ])
  setResponseHeader("Cache-Control", "private, no-store")
  const actor = await requireSessionActor(getRequest())
  if (
    actor.workspaceId !== data.workspaceId ||
    actor.authentication.kind !== "session" ||
    actor.authentication.sessionId !== data.sessionId
  )
    throw new Error("The active session changed. Reload before importing.")
  return { actor, service }
}
const prepareLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importIdentitySchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.prepareImport(actor))
  })
export const prepareLegacyImport = serverCall(
  prepareLegacyImportOnStart,
  prepareLegacyImportOnRust
)
const loadLegacyImportsOnStart = createServerFn({ method: "GET" })
  .validator(importIdentitySchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.readImports(actor))
  })
export const loadLegacyImports = serverCall(
  loadLegacyImportsOnStart,
  loadLegacyImportsOnRust
)
const executeLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.runImportBatch(actor, data))
  })
export const executeLegacyImport = serverCall(
  executeLegacyImportOnStart,
  executeLegacyImportOnRust
)
const resolveLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importChoiceSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.chooseImportConflict(actor, data))
  })
export const resolveLegacyImport = serverCall(
  resolveLegacyImportOnStart,
  resolveLegacyImportOnRust
)
const bindLegacyImportFileOnStart = createServerFn({ method: "POST" })
  .validator(importFileRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.finalizeImportFile(actor, data))
  })
export const bindLegacyImportFile = serverCall(
  bindLegacyImportFileOnStart,
  bindLegacyImportFileOnRust
)

const retryLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.retryImportRecords(actor, data))
  })
export const retryLegacyImport = serverCall(
  retryLegacyImportOnStart,
  retryLegacyImportOnRust
)

const loadLegacyImportOnStart = createServerFn({ method: "GET" })
  .validator(importRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.readImport(actor, data.id))
  })
export const loadLegacyImport = serverCall(
  loadLegacyImportOnStart,
  loadLegacyImportOnRust
)

const pauseLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.pauseAutomaticImport(actor, data))
  })
export const pauseLegacyImport = serverCall(
  pauseLegacyImportOnStart,
  pauseLegacyImportOnRust
)

const reconcileLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importCutoverSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.cutoverImport(actor, data))
  })
export const reconcileLegacyImport = serverCall(
  reconcileLegacyImportOnStart,
  reconcileLegacyImportOnRust
)

const downloadLegacyImportReportOnStart = createServerFn({ method: "GET" })
  .validator(importRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.downloadImportReport(actor, data.id))
  })
export const downloadLegacyImportReport = serverCall(
  downloadLegacyImportReportOnStart,
  downloadLegacyImportReportOnRust
)

async function prepareLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof prepareLegacyImportOnStart>
}): Promise<CallResult<typeof prepareLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/prepare", { body: data })
  )
}

async function loadLegacyImportsOnRust({
  data,
}: {
  data: CallData<typeof loadLegacyImportsOnStart>
}): Promise<CallResult<typeof loadLegacyImportsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports", { body: data })
  )
}

async function executeLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof executeLegacyImportOnStart>
}): Promise<CallResult<typeof executeLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/batch", { body: data })
  )
}

async function resolveLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof resolveLegacyImportOnStart>
}): Promise<CallResult<typeof resolveLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/choose", { body: data })
  )
}

async function bindLegacyImportFileOnRust({
  data,
}: {
  data: CallData<typeof bindLegacyImportFileOnStart>
}): Promise<CallResult<typeof bindLegacyImportFileOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/file", { body: data })
  )
}

async function retryLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof retryLegacyImportOnStart>
}): Promise<CallResult<typeof retryLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/retry", { body: data })
  )
}

async function loadLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof loadLegacyImportOnStart>
}): Promise<CallResult<typeof loadLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/read", { body: data })
  )
}

async function pauseLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof pauseLegacyImportOnStart>
}): Promise<CallResult<typeof pauseLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/pause", { body: data })
  )
}

async function reconcileLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof reconcileLegacyImportOnStart>
}): Promise<CallResult<typeof reconcileLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/cutover", { body: data })
  )
}

async function downloadLegacyImportReportOnRust({
  data,
}: {
  data: CallData<typeof downloadLegacyImportReportOnStart>
}): Promise<CallResult<typeof downloadLegacyImportReportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/report", { body: data })
  )
}
