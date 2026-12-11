import { createServerFn } from "@tanstack/react-start"
import { z } from "zod"
import {
  callIdSchema,
  connectCallSchema,
  importCallSchema,
  noteInputSchema,
  retentionInputSchema,
} from "@/lib/calls"
import {
  serverCall,
  rustCommand,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

async function dependencies() {
  const [{ getRequest }, { requireSessionActor }, service] = await Promise.all([
    import("@tanstack/react-start/server"),
    import("@/adapters/auth/session-actor.server"),
    import("@/application/calls/calls.server"),
  ])
  return { actor: await requireSessionActor(getRequest()), service }
}
const loadCallsOnStart = createServerFn({ method: "GET" })
  .validator(z.object({ teamId: z.string().uuid().optional() }))
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.listCalls(actor, data.teamId)
  })
export const loadCalls = serverCall(loadCallsOnStart, loadCallsOnRust)
const loadCallOnStart = createServerFn({ method: "GET" })
  .validator(callIdSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.readCall(actor, data.callId)
  })
export const loadCall = serverCall(loadCallOnStart, loadCallOnRust)
const uploadCallOnStart = createServerFn({ method: "POST" })
  .validator(importCallSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.importCall(actor, data)
  })
export const uploadCall = serverCall(uploadCallOnStart, uploadCallOnRust)
const addNoteOnStart = createServerFn({ method: "POST" })
  .validator(noteInputSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.addCallNote(actor, data)
  })
export const addNote = serverCall(addNoteOnStart, addNoteOnRust)
const updateCallActionOnStart = createServerFn({ method: "POST" })
  .validator(
    callIdSchema.extend({ actionId: z.string().uuid(), completed: z.boolean() })
  )
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.setCallAction(actor, data)
  })
export const updateCallAction = serverCall(
  updateCallActionOnStart,
  updateCallActionOnRust
)
const updateCallRetentionOnStart = createServerFn({ method: "POST" })
  .validator(retentionInputSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.saveRetention(actor, data.days)
  })
export const updateCallRetention = serverCall(
  updateCallRetentionOnStart,
  updateCallRetentionOnRust
)
const connectMeetingProviderOnStart = createServerFn({ method: "POST" })
  .validator(connectCallSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.beginConnection(actor, data.provider, data.teamId)
  })
export const connectMeetingProvider = serverCall(
  connectMeetingProviderOnStart,
  connectMeetingProviderOnRust
)
const disconnectMeetingProviderOnStart = createServerFn({ method: "POST" })
  .validator(z.object({ id: z.string().uuid() }))
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.disconnectCallProvider(actor, data.id)
  })
export const disconnectMeetingProvider = serverCall(
  disconnectMeetingProviderOnStart,
  disconnectMeetingProviderOnRust
)
const syncMeetingCallsOnStart = createServerFn({ method: "POST" }).handler(
  async () => {
    const { actor, service } = await dependencies()
    return service.syncCalls(actor)
  }
)
export const syncMeetingCalls = serverCall(
  syncMeetingCallsOnStart,
  syncMeetingCallsOnRust
)
const generateCallRecapOnStart = createServerFn({ method: "POST" })
  .validator(callIdSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.summarizeCall(actor, data.callId)
  })
export const generateCallRecap = serverCall(
  generateCallRecapOnStart,
  generateCallRecapOnRust
)

async function loadCallsOnRust({
  data,
}: {
  data: CallData<typeof loadCallsOnStart>
}): Promise<CallResult<typeof loadCallsOnStart>> {
  return rustCommand("/api/workspace/calls", data)
}

async function loadCallOnRust({
  data,
}: {
  data: CallData<typeof loadCallOnStart>
}): Promise<CallResult<typeof loadCallOnStart>> {
  return rustCommand("/api/workspace/calls/read", data)
}

async function uploadCallOnRust({
  data,
}: {
  data: CallData<typeof uploadCallOnStart>
}): Promise<CallResult<typeof uploadCallOnStart>> {
  return rustCommand("/api/workspace/calls/import", data)
}

async function addNoteOnRust({
  data,
}: {
  data: CallData<typeof addNoteOnStart>
}): Promise<CallResult<typeof addNoteOnStart>> {
  await rustCommand("/api/workspace/calls/notes", data)
}

async function updateCallActionOnRust({
  data,
}: {
  data: CallData<typeof updateCallActionOnStart>
}): Promise<CallResult<typeof updateCallActionOnStart>> {
  await rustCommand("/api/workspace/calls/actions", data)
}

async function updateCallRetentionOnRust({
  data,
}: {
  data: CallData<typeof updateCallRetentionOnStart>
}): Promise<CallResult<typeof updateCallRetentionOnStart>> {
  await rustCommand("/api/workspace/calls/retention", data)
}

async function connectMeetingProviderOnRust({
  data,
}: {
  data: CallData<typeof connectMeetingProviderOnStart>
}): Promise<CallResult<typeof connectMeetingProviderOnStart>> {
  return rustCommand("/api/workspace/calls/connect", data)
}

async function disconnectMeetingProviderOnRust({
  data,
}: {
  data: CallData<typeof disconnectMeetingProviderOnStart>
}): Promise<CallResult<typeof disconnectMeetingProviderOnStart>> {
  await rustCommand("/api/workspace/calls/disconnect", data)
}

async function syncMeetingCallsOnRust(): Promise<
  CallResult<typeof syncMeetingCallsOnStart>
> {
  return rustCommand("/api/workspace/calls/sync")
}

async function generateCallRecapOnRust({
  data,
}: {
  data: CallData<typeof generateCallRecapOnStart>
}): Promise<CallResult<typeof generateCallRecapOnStart>> {
  await rustCommand("/api/workspace/calls/summary", data)
}
