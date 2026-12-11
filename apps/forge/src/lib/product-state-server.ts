import { createServerFn } from "@tanstack/react-start"
import { productStateCommandSchema } from "./product-state-contract"
import type { ProductStateSnapshot } from "./product-state-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadProductStateRequestOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const [{ getRequest, setResponseHeader }, { requireSessionActor }, service] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/product-state/product-state.server"),
    ])
  setResponseHeader("Cache-Control", "private, no-store")
  return service.readProductState(await requireSessionActor(getRequest()))
})
const loadProductStateRequest = serverCall(
  loadProductStateRequestOnStart,
  loadProductStateRequestOnRust
)
const persistProductStateOnStart = createServerFn({ method: "POST" })
  .validator(productStateCommandSchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/product-state/product-state.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    return service.saveProductState(
      await requireSessionActor(getRequest()),
      data
    )
  })
export const persistProductState = serverCall(
  persistProductStateOnStart,
  persistProductStateOnRust
)

let readSequence = 0
export async function loadProductState(): Promise<ProductStateSnapshot> {
  const requestSequence = ++readSequence
  return { ...(await loadProductStateRequest()), requestSequence }
}

async function loadProductStateRequestOnRust(): Promise<
  CallResult<typeof loadProductStateRequestOnStart>
> {
  return rustRequest("GET", "/api/workspace/product-state")
}

async function persistProductStateOnRust({
  data,
}: {
  data: CallData<typeof persistProductStateOnStart>
}): Promise<CallResult<typeof persistProductStateOnStart>> {
  return rustRequest("POST", "/api/workspace/product-state", { body: data })
}
