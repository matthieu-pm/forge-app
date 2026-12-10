import { createServerFn } from "@tanstack/react-start"
import {
  serverCall,
  rustRequest,
  type CallResult,
  type Wire,
} from "@/lib/server-transport/transport"

const loadWorkspaceBillingOnStart = createServerFn({ method: "GET" }).handler(
  async () => {
    const [{ getRequest }, { getWorkspaceBillingForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/billing-server"),
      ])
    return getWorkspaceBillingForRequest(getRequest())
  }
)
export const loadWorkspaceBilling = serverCall(
  loadWorkspaceBillingOnStart,
  loadWorkspaceBillingOnRust
)

async function loadWorkspaceBillingOnRust(): Promise<
  CallResult<typeof loadWorkspaceBillingOnStart>
> {
  return rustRequest<Wire<CallResult<typeof loadWorkspaceBillingOnStart>>>(
    "GET",
    "/api/workspace/billing"
  )
}
