import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./cycle-state.start"
export const loadSharedTeamCycles = serverCall<
  typeof Start.loadSharedTeamCyclesOnStart
>(loadSharedTeamCyclesOnRust)

async function loadSharedTeamCyclesOnRust({
  data,
}: {
  data: CallData<typeof Start.loadSharedTeamCyclesOnStart>
}): Promise<CallResult<typeof Start.loadSharedTeamCyclesOnStart>> {
  return rustRequest("POST", "/api/workspace/cycles", { body: data })
}
