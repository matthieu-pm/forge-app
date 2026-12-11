import { createServerFn } from "@tanstack/react-start"
import { z } from "zod"
import {
  callIdSchema,
  connectCallSchema,
  importCallSchema,
  noteInputSchema,
  retentionInputSchema,
} from "@/lib/calls"
import { provideStart } from "@/lib/server-transport/transport"
import {
  loadCalls,
  loadCall,
  uploadCall,
  addNote,
  updateCallAction,
  updateCallRetention,
  connectMeetingProvider,
  disconnectMeetingProvider,
  syncMeetingCalls,
  generateCallRecap,
} from "./calls-state"

export async function dependencies() {
  const [{ getRequest }, { requireSessionActor }, service] = await Promise.all([
    import("@tanstack/react-start/server"),
    import("@/adapters/auth/session-actor.server"),
    import("@/application/calls/calls.server"),
  ])
  return { actor: await requireSessionActor(getRequest()), service }
}

export const loadCallsOnStart = createServerFn({ method: "GET" })
  .validator(z.object({ teamId: z.string().uuid().optional() }))
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.listCalls(actor, data.teamId)
  })

export const loadCallOnStart = createServerFn({ method: "GET" })
  .validator(callIdSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.readCall(actor, data.callId)
  })

export const uploadCallOnStart = createServerFn({ method: "POST" })
  .validator(importCallSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.importCall(actor, data)
  })

export const addNoteOnStart = createServerFn({ method: "POST" })
  .validator(noteInputSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.addCallNote(actor, data)
  })

export const updateCallActionOnStart = createServerFn({ method: "POST" })
  .validator(
    callIdSchema.extend({ actionId: z.string().uuid(), completed: z.boolean() })
  )
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.setCallAction(actor, data)
  })

export const updateCallRetentionOnStart = createServerFn({ method: "POST" })
  .validator(retentionInputSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.saveRetention(actor, data.days)
  })

export const connectMeetingProviderOnStart = createServerFn({ method: "POST" })
  .validator(connectCallSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.beginConnection(actor, data.provider, data.teamId)
  })

export const disconnectMeetingProviderOnStart = createServerFn({
  method: "POST",
})
  .validator(z.object({ id: z.string().uuid() }))
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.disconnectCallProvider(actor, data.id)
  })

export const syncMeetingCallsOnStart = createServerFn({
  method: "POST",
}).handler(async () => {
  const { actor, service } = await dependencies()
  return service.syncCalls(actor)
})

export const generateCallRecapOnStart = createServerFn({ method: "POST" })
  .validator(callIdSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await dependencies()
    return service.summarizeCall(actor, data.callId)
  })

provideStart(loadCalls, loadCallsOnStart)
provideStart(loadCall, loadCallOnStart)
provideStart(uploadCall, uploadCallOnStart)
provideStart(addNote, addNoteOnStart)
provideStart(updateCallAction, updateCallActionOnStart)
provideStart(updateCallRetention, updateCallRetentionOnStart)
provideStart(connectMeetingProvider, connectMeetingProviderOnStart)
provideStart(disconnectMeetingProvider, disconnectMeetingProviderOnStart)
provideStart(syncMeetingCalls, syncMeetingCallsOnStart)
provideStart(generateCallRecap, generateCallRecapOnStart)
