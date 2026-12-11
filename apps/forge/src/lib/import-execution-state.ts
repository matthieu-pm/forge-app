import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./import-execution-state.start"
export const prepareLegacyImport = serverCall<
  typeof Start.prepareLegacyImportOnStart
>(prepareLegacyImportOnRust)
export const loadLegacyImports = serverCall<
  typeof Start.loadLegacyImportsOnStart
>(loadLegacyImportsOnRust)
export const executeLegacyImport = serverCall<
  typeof Start.executeLegacyImportOnStart
>(executeLegacyImportOnRust)
export const resolveLegacyImport = serverCall<
  typeof Start.resolveLegacyImportOnStart
>(resolveLegacyImportOnRust)
export const bindLegacyImportFile = serverCall<
  typeof Start.bindLegacyImportFileOnStart
>(bindLegacyImportFileOnRust)
export const retryLegacyImport = serverCall<
  typeof Start.retryLegacyImportOnStart
>(retryLegacyImportOnRust)
export const loadLegacyImport = serverCall<
  typeof Start.loadLegacyImportOnStart
>(loadLegacyImportOnRust)
export const pauseLegacyImport = serverCall<
  typeof Start.pauseLegacyImportOnStart
>(pauseLegacyImportOnRust)
export const reconcileLegacyImport = serverCall<
  typeof Start.reconcileLegacyImportOnStart
>(reconcileLegacyImportOnRust)
export const downloadLegacyImportReport = serverCall<
  typeof Start.downloadLegacyImportReportOnStart
>(downloadLegacyImportReportOnRust)

async function prepareLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof Start.prepareLegacyImportOnStart>
}): Promise<CallResult<typeof Start.prepareLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/prepare", { body: data })
  )
}

async function loadLegacyImportsOnRust({
  data,
}: {
  data: CallData<typeof Start.loadLegacyImportsOnStart>
}): Promise<CallResult<typeof Start.loadLegacyImportsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports", { body: data })
  )
}

async function executeLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof Start.executeLegacyImportOnStart>
}): Promise<CallResult<typeof Start.executeLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/batch", { body: data })
  )
}

async function resolveLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof Start.resolveLegacyImportOnStart>
}): Promise<CallResult<typeof Start.resolveLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/choose", { body: data })
  )
}

async function bindLegacyImportFileOnRust({
  data,
}: {
  data: CallData<typeof Start.bindLegacyImportFileOnStart>
}): Promise<CallResult<typeof Start.bindLegacyImportFileOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/file", { body: data })
  )
}

async function retryLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof Start.retryLegacyImportOnStart>
}): Promise<CallResult<typeof Start.retryLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/retry", { body: data })
  )
}

async function loadLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof Start.loadLegacyImportOnStart>
}): Promise<CallResult<typeof Start.loadLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/read", { body: data })
  )
}

async function pauseLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof Start.pauseLegacyImportOnStart>
}): Promise<CallResult<typeof Start.pauseLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/pause", { body: data })
  )
}

async function reconcileLegacyImportOnRust({
  data,
}: {
  data: CallData<typeof Start.reconcileLegacyImportOnStart>
}): Promise<CallResult<typeof Start.reconcileLegacyImportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/cutover", { body: data })
  )
}

async function downloadLegacyImportReportOnRust({
  data,
}: {
  data: CallData<typeof Start.downloadLegacyImportReportOnStart>
}): Promise<CallResult<typeof Start.downloadLegacyImportReportOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/imports/report", { body: data })
  )
}
