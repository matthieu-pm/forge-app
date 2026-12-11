import {
  serverCall,
  rustRequest,
  type CallResult,
  type Wire,
} from "@/lib/server-transport/transport"
import type * as Start from "./billing-state.start"
export const loadWorkspaceBilling = serverCall<
  typeof Start.loadWorkspaceBillingOnStart
>(loadWorkspaceBillingOnRust)

async function loadWorkspaceBillingOnRust(): Promise<
  CallResult<typeof Start.loadWorkspaceBillingOnStart>
> {
  return rustRequest<
    Wire<CallResult<typeof Start.loadWorkspaceBillingOnStart>>
  >("GET", "/api/workspace/billing")
}
