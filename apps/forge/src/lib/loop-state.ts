import {
  serverCall,
  inBand,
  isServerCallError,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./loop-state.start"
export const loadTeamLoops =
  serverCall<typeof Start.loadTeamLoopsOnStart>(loadTeamLoopsOnRust)
export const persistTeamLoop = serverCall<typeof Start.persistTeamLoopOnStart>(
  persistTeamLoopOnRust
)

async function loadTeamLoopsOnRust({
  data,
}: {
  data: CallData<typeof Start.loadTeamLoopsOnStart>
}): Promise<CallResult<typeof Start.loadTeamLoopsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/loops/read", { body: data })
  )
}

async function persistTeamLoopOnRust({
  data,
}: {
  data: CallData<typeof Start.persistTeamLoopOnStart>
}): Promise<CallResult<typeof Start.persistTeamLoopOnStart>> {
  // Policy, validation and access refusals come back in-band, as before.
  return JSON.stringify(
    await inBand(
      rustRequest("POST", "/api/workspace/loops", { body: data }),
      (error) => {
        if (
          !isServerCallError(error, {
            code: ["INVALID_LOOP", "INVALID_BODY", "FORBIDDEN"],
          })
        )
          throw error
        return { status: "rejected", message: error.detail }
      }
    )
  )
}
