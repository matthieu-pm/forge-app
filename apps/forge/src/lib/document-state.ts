import { createServerFn } from "@tanstack/react-start"
import { z } from "zod"
import {
  documentCommandSchema,
  documentSourceSchema,
} from "./document-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const binding = z.object({
  workspaceId: z.string().min(1),
  sessionId: z.string().min(1),
})
async function context(data: z.infer<typeof binding>) {
  const [{ getRequest, setResponseHeader }, { requireSessionActor }] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
    ])
  setResponseHeader("Cache-Control", "private, no-store")
  const actor = await requireSessionActor(getRequest())
  if (
    actor.workspaceId !== data.workspaceId ||
    actor.authentication.kind !== "session" ||
    actor.authentication.sessionId !== data.sessionId
  )
    throw new Error("The active session changed. Reload before continuing.")
  return actor
}
const loadSharedDocumentsOnStart = createServerFn({ method: "GET" })
  .validator(
    binding.extend({
      source: documentSourceSchema.optional(),
      id: z.uuid().optional(),
    })
  )
  .handler(async ({ data }) => {
    const actor = await context(data)
    const { readDocuments } =
      await import("@/application/documents/documents.server")
    return JSON.stringify(await readDocuments(actor, data))
  })
export const loadSharedDocuments = serverCall(
  loadSharedDocumentsOnStart,
  loadSharedDocumentsOnRust
)
const loadDocumentHistoryOnStart = createServerFn({ method: "GET" })
  .validator(
    binding.extend({
      id: z.uuid(),
      before: z.number().int().positive().optional(),
    })
  )
  .handler(async ({ data }) => {
    const actor = await context(data)
    const { readDocumentHistory } =
      await import("@/application/documents/documents.server")
    return JSON.stringify(
      await readDocumentHistory(actor, data.id, data.before)
    )
  })
export const loadDocumentHistory = serverCall(
  loadDocumentHistoryOnStart,
  loadDocumentHistoryOnRust
)
const persistSharedDocumentOnStart = createServerFn({ method: "POST" })
  .validator(
    binding.extend({ commandKey: z.uuid(), command: documentCommandSchema })
  )
  .handler(async ({ data }) => {
    const actor = await context(data)
    const { commandDocument } =
      await import("@/application/documents/documents.server")
    return JSON.stringify(
      await commandDocument(actor, data.commandKey, data.command)
    )
  })
export const persistSharedDocument = serverCall(
  persistSharedDocumentOnStart,
  persistSharedDocumentOnRust
)

async function loadSharedDocumentsOnRust({
  data,
}: {
  data: CallData<typeof loadSharedDocumentsOnStart>
}): Promise<CallResult<typeof loadSharedDocumentsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/documents/read", { body: data })
  )
}

async function loadDocumentHistoryOnRust({
  data,
}: {
  data: CallData<typeof loadDocumentHistoryOnStart>
}): Promise<CallResult<typeof loadDocumentHistoryOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/documents/history", {
      body: data,
    })
  )
}

async function persistSharedDocumentOnRust({
  data,
}: {
  data: CallData<typeof persistSharedDocumentOnStart>
}): Promise<CallResult<typeof persistSharedDocumentOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/documents", { body: data })
  )
}
