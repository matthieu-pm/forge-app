import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./team-resources-state.start"
export const loadTeamResources = serverCall<
  typeof Start.loadTeamResourcesOnStart
>(loadTeamResourcesOnRust)
export const persistTeamResources = serverCall<
  typeof Start.persistTeamResourcesOnStart
>(persistTeamResourcesOnRust)

async function loadTeamResourcesOnRust({
  data,
}: {
  data: CallData<typeof Start.loadTeamResourcesOnStart>
}): Promise<CallResult<typeof Start.loadTeamResourcesOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/team-resources/read", {
      body: data,
    })
  )
}

async function persistTeamResourcesOnRust({
  data,
}: {
  data: CallData<typeof Start.persistTeamResourcesOnStart>
}): Promise<CallResult<typeof Start.persistTeamResourcesOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/team-resources", { body: data })
  )
}
