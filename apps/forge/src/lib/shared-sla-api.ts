import { createServerFn } from "@tanstack/react-start"
import {
  slaPolicyCommandSchema,
  slaReadSchema,
  slaReconciliationSchema,
} from "./shared-sla-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadSharedSlaPolicyOnStart = createServerFn({ method: "GET" })
  .validator(slaReadSchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/sla/sla-policy.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    return service.readSlaPolicy(await requireSessionActor(getRequest()), data)
  })
export const loadSharedSlaPolicy = serverCall(
  loadSharedSlaPolicyOnStart,
  loadSharedSlaPolicyOnRust
)
const persistSharedSlaPolicyOnStart = createServerFn({ method: "POST" })
  .validator(slaPolicyCommandSchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/sla/sla-policy.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    return service.saveSlaPolicy(await requireSessionActor(getRequest()), data)
  })
export const persistSharedSlaPolicy = serverCall(
  persistSharedSlaPolicyOnStart,
  persistSharedSlaPolicyOnRust
)
const reconcileSharedSlaGateOnStart = createServerFn({ method: "POST" })
  .validator(slaReconciliationSchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/sla/sla-policy.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    return service.reconcileSlaGate(
      await requireSessionActor(getRequest()),
      data
    )
  })
export const reconcileSharedSlaGate = serverCall(
  reconcileSharedSlaGateOnStart,
  reconcileSharedSlaGateOnRust
)

async function loadSharedSlaPolicyOnRust({
  data,
}: {
  data: CallData<typeof loadSharedSlaPolicyOnStart>
}): Promise<CallResult<typeof loadSharedSlaPolicyOnStart>> {
  return rustRequest("POST", "/api/workspace/sla", { body: data })
}

async function persistSharedSlaPolicyOnRust({
  data,
}: {
  data: CallData<typeof persistSharedSlaPolicyOnStart>
}): Promise<CallResult<typeof persistSharedSlaPolicyOnStart>> {
  return rustRequest("POST", "/api/workspace/sla/save", { body: data })
}

async function reconcileSharedSlaGateOnRust({
  data,
}: {
  data: CallData<typeof reconcileSharedSlaGateOnStart>
}): Promise<CallResult<typeof reconcileSharedSlaGateOnStart>> {
  return rustRequest("POST", "/api/workspace/sla/reconcile", { body: data })
}
