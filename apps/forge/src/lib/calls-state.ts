import {
  serverCall,
  rustCommand,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./calls-state.start"
export const loadCalls =
  serverCall<typeof Start.loadCallsOnStart>(loadCallsOnRust)
export const loadCall = serverCall<typeof Start.loadCallOnStart>(loadCallOnRust)
export const uploadCall =
  serverCall<typeof Start.uploadCallOnStart>(uploadCallOnRust)
export const addNote = serverCall<typeof Start.addNoteOnStart>(addNoteOnRust)
export const updateCallAction = serverCall<
  typeof Start.updateCallActionOnStart
>(updateCallActionOnRust)
export const updateCallRetention = serverCall<
  typeof Start.updateCallRetentionOnStart
>(updateCallRetentionOnRust)
export const connectMeetingProvider = serverCall<
  typeof Start.connectMeetingProviderOnStart
>(connectMeetingProviderOnRust)
export const disconnectMeetingProvider = serverCall<
  typeof Start.disconnectMeetingProviderOnStart
>(disconnectMeetingProviderOnRust)
export const syncMeetingCalls = serverCall<
  typeof Start.syncMeetingCallsOnStart
>(syncMeetingCallsOnRust)
export const generateCallRecap = serverCall<
  typeof Start.generateCallRecapOnStart
>(generateCallRecapOnRust)

async function loadCallsOnRust({
  data,
}: {
  data: CallData<typeof Start.loadCallsOnStart>
}): Promise<CallResult<typeof Start.loadCallsOnStart>> {
  return rustCommand("/api/workspace/calls", data)
}

async function loadCallOnRust({
  data,
}: {
  data: CallData<typeof Start.loadCallOnStart>
}): Promise<CallResult<typeof Start.loadCallOnStart>> {
  return rustCommand("/api/workspace/calls/read", data)
}

async function uploadCallOnRust({
  data,
}: {
  data: CallData<typeof Start.uploadCallOnStart>
}): Promise<CallResult<typeof Start.uploadCallOnStart>> {
  return rustCommand("/api/workspace/calls/import", data)
}

async function addNoteOnRust({
  data,
}: {
  data: CallData<typeof Start.addNoteOnStart>
}): Promise<CallResult<typeof Start.addNoteOnStart>> {
  await rustCommand("/api/workspace/calls/notes", data)
}

async function updateCallActionOnRust({
  data,
}: {
  data: CallData<typeof Start.updateCallActionOnStart>
}): Promise<CallResult<typeof Start.updateCallActionOnStart>> {
  await rustCommand("/api/workspace/calls/actions", data)
}

async function updateCallRetentionOnRust({
  data,
}: {
  data: CallData<typeof Start.updateCallRetentionOnStart>
}): Promise<CallResult<typeof Start.updateCallRetentionOnStart>> {
  await rustCommand("/api/workspace/calls/retention", data)
}

async function connectMeetingProviderOnRust({
  data,
}: {
  data: CallData<typeof Start.connectMeetingProviderOnStart>
}): Promise<CallResult<typeof Start.connectMeetingProviderOnStart>> {
  return rustCommand("/api/workspace/calls/connect", data)
}

async function disconnectMeetingProviderOnRust({
  data,
}: {
  data: CallData<typeof Start.disconnectMeetingProviderOnStart>
}): Promise<CallResult<typeof Start.disconnectMeetingProviderOnStart>> {
  await rustCommand("/api/workspace/calls/disconnect", data)
}

async function syncMeetingCallsOnRust(): Promise<
  CallResult<typeof Start.syncMeetingCallsOnStart>
> {
  return rustCommand("/api/workspace/calls/sync")
}

async function generateCallRecapOnRust({
  data,
}: {
  data: CallData<typeof Start.generateCallRecapOnStart>
}): Promise<CallResult<typeof Start.generateCallRecapOnStart>> {
  await rustCommand("/api/workspace/calls/summary", data)
}
