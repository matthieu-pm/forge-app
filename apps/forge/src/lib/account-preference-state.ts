import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./account-preference-state.start"
export const loadStartedAssignmentAvailability = serverCall<
  typeof Start.loadStartedAssignmentAvailabilityOnStart
>(loadStartedAssignmentAvailabilityOnRust)
export const loadAccountPreferences = serverCall<
  typeof Start.loadAccountPreferencesOnStart
>(loadAccountPreferencesOnRust)
export const saveAccountPreferences = serverCall<
  typeof Start.saveAccountPreferencesOnStart
>(saveAccountPreferencesOnRust)

async function loadStartedAssignmentAvailabilityOnRust(): Promise<
  CallResult<typeof Start.loadStartedAssignmentAvailabilityOnStart>
> {
  return rustRequest("GET", "/api/workspace/preferences/started-assignment")
}

async function loadAccountPreferencesOnRust(options?: {
  data?: CallData<typeof Start.loadAccountPreferencesOnStart>
}): Promise<CallResult<typeof Start.loadAccountPreferencesOnStart>> {
  return rustRequest("GET", "/api/workspace/preferences", {
    query: { scope: options?.data?.scope },
  })
}

async function saveAccountPreferencesOnRust({
  data,
}: {
  data: CallData<typeof Start.saveAccountPreferencesOnStart>
}): Promise<CallResult<typeof Start.saveAccountPreferencesOnStart>> {
  return rustRequest("POST", "/api/workspace/preferences", { body: data })
}
