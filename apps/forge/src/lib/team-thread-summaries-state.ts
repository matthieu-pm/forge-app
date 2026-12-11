import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./team-thread-summaries-state.start"
export const loadTeamThreadSummariesAccess = serverCall<
  typeof Start.loadTeamThreadSummariesAccessOnStart
>(loadTeamThreadSummariesAccessOnRust)

async function loadTeamThreadSummariesAccessOnRust({
  data,
}: {
  data: CallData<typeof Start.loadTeamThreadSummariesAccessOnStart>
}): Promise<CallResult<typeof Start.loadTeamThreadSummariesAccessOnStart>> {
  return rustRequest(
    "GET",
    `/api/workspace/teams/${encodeURIComponent(data.slug.trim().toLowerCase())}/thread-summaries`
  )
}
