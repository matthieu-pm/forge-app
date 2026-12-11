import { createServerFn } from "@tanstack/react-start"
import {
  importChoiceSchema,
  importCutoverSchema,
  importFileRequestSchema,
  importIdentitySchema,
  importRequestSchema,
} from "./import-execution-contract"
import { provideStart } from "@/lib/server-transport/transport"
import {
  prepareLegacyImport,
  loadLegacyImports,
  executeLegacyImport,
  resolveLegacyImport,
  bindLegacyImportFile,
  retryLegacyImport,
  loadLegacyImport,
  pauseLegacyImport,
  reconcileLegacyImport,
  downloadLegacyImportReport,
} from "./import-execution-state"

export async function context(data: {
  workspaceId: string
  sessionId: string
}) {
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

export const prepareLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importIdentitySchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.prepareImport(actor))
  })

export const loadLegacyImportsOnStart = createServerFn({ method: "GET" })
  .validator(importIdentitySchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.readImports(actor))
  })

export const executeLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.runImportBatch(actor, data))
  })

export const resolveLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importChoiceSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.chooseImportConflict(actor, data))
  })

export const bindLegacyImportFileOnStart = createServerFn({ method: "POST" })
  .validator(importFileRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.finalizeImportFile(actor, data))
  })

export const retryLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.retryImportRecords(actor, data))
  })

export const loadLegacyImportOnStart = createServerFn({ method: "GET" })
  .validator(importRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.readImport(actor, data.id))
  })

export const pauseLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.pauseAutomaticImport(actor, data))
  })

export const reconcileLegacyImportOnStart = createServerFn({ method: "POST" })
  .validator(importCutoverSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.cutoverImport(actor, data))
  })

export const downloadLegacyImportReportOnStart = createServerFn({
  method: "GET",
})
  .validator(importRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await context(data)
    return JSON.stringify(await service.downloadImportReport(actor, data.id))
  })

provideStart(prepareLegacyImport, prepareLegacyImportOnStart)
provideStart(loadLegacyImports, loadLegacyImportsOnStart)
provideStart(executeLegacyImport, executeLegacyImportOnStart)
provideStart(resolveLegacyImport, resolveLegacyImportOnStart)
provideStart(bindLegacyImportFile, bindLegacyImportFileOnStart)
provideStart(retryLegacyImport, retryLegacyImportOnStart)
provideStart(loadLegacyImport, loadLegacyImportOnStart)
provideStart(pauseLegacyImport, pauseLegacyImportOnStart)
provideStart(reconcileLegacyImport, reconcileLegacyImportOnStart)
provideStart(downloadLegacyImportReport, downloadLegacyImportReportOnStart)
