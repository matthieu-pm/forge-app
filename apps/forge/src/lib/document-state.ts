import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./document-state.start"
export const loadSharedDocuments = serverCall<
  typeof Start.loadSharedDocumentsOnStart
>(loadSharedDocumentsOnRust)
export const loadDocumentHistory = serverCall<
  typeof Start.loadDocumentHistoryOnStart
>(loadDocumentHistoryOnRust)
export const persistSharedDocument = serverCall<
  typeof Start.persistSharedDocumentOnStart
>(persistSharedDocumentOnRust)

async function loadSharedDocumentsOnRust({
  data,
}: {
  data: CallData<typeof Start.loadSharedDocumentsOnStart>
}): Promise<CallResult<typeof Start.loadSharedDocumentsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/documents/read", { body: data })
  )
}

async function loadDocumentHistoryOnRust({
  data,
}: {
  data: CallData<typeof Start.loadDocumentHistoryOnStart>
}): Promise<CallResult<typeof Start.loadDocumentHistoryOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/documents/history", {
      body: data,
    })
  )
}

async function persistSharedDocumentOnRust({
  data,
}: {
  data: CallData<typeof Start.persistSharedDocumentOnStart>
}): Promise<CallResult<typeof Start.persistSharedDocumentOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/documents", { body: data })
  )
}
