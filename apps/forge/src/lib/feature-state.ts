import {
  serverCall,
  rustRequest,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./feature-state.start"
export const loadFeatureAvailability = serverCall<
  typeof Start.loadFeatureAvailabilityOnStart
>(loadFeatureAvailabilityOnRust)

async function loadFeatureAvailabilityOnRust(): Promise<
  CallResult<typeof Start.loadFeatureAvailabilityOnStart>
> {
  return rustRequest("GET", "/api/workspace/features")
}
