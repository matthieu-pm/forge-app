import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./shared-sla-api.start"
export const loadSharedSlaPolicy = serverCall<
  typeof Start.loadSharedSlaPolicyOnStart
>(loadSharedSlaPolicyOnRust)
export const persistSharedSlaPolicy = serverCall<
  typeof Start.persistSharedSlaPolicyOnStart
>(persistSharedSlaPolicyOnRust)
export const reconcileSharedSlaGate = serverCall<
  typeof Start.reconcileSharedSlaGateOnStart
>(reconcileSharedSlaGateOnRust)

async function loadSharedSlaPolicyOnRust({
  data,
}: {
  data: CallData<typeof Start.loadSharedSlaPolicyOnStart>
}): Promise<CallResult<typeof Start.loadSharedSlaPolicyOnStart>> {
  return rustRequest("POST", "/api/workspace/sla", { body: data })
}

async function persistSharedSlaPolicyOnRust({
  data,
}: {
  data: CallData<typeof Start.persistSharedSlaPolicyOnStart>
}): Promise<CallResult<typeof Start.persistSharedSlaPolicyOnStart>> {
  return rustRequest("POST", "/api/workspace/sla/save", { body: data })
}

async function reconcileSharedSlaGateOnRust({
  data,
}: {
  data: CallData<typeof Start.reconcileSharedSlaGateOnStart>
}): Promise<CallResult<typeof Start.reconcileSharedSlaGateOnStart>> {
  return rustRequest("POST", "/api/workspace/sla/reconcile", { body: data })
}
