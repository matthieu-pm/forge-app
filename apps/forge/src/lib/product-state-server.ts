import type { ProductStateSnapshot } from "./product-state-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./product-state-server.start"
export const loadProductStateRequest = serverCall<
  typeof Start.loadProductStateRequestOnStart
>(loadProductStateRequestOnRust)
export const persistProductState = serverCall<
  typeof Start.persistProductStateOnStart
>(persistProductStateOnRust)

let readSequence = 0
export async function loadProductState(): Promise<ProductStateSnapshot> {
  const requestSequence = ++readSequence
  return { ...(await loadProductStateRequest()), requestSequence }
}

async function loadProductStateRequestOnRust(): Promise<
  CallResult<typeof Start.loadProductStateRequestOnStart>
> {
  return rustRequest("GET", "/api/workspace/product-state")
}

async function persistProductStateOnRust({
  data,
}: {
  data: CallData<typeof Start.persistProductStateOnStart>
}): Promise<CallResult<typeof Start.persistProductStateOnStart>> {
  return rustRequest("POST", "/api/workspace/product-state", { body: data })
}
