import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./issue-engagement-state.start"
export const persistIssueEngagement = serverCall<
  typeof Start.persistIssueEngagementOnStart
>(persistIssueEngagementOnRust)

async function persistIssueEngagementOnRust({
  data,
}: {
  data: CallData<typeof Start.persistIssueEngagementOnStart>
}): Promise<CallResult<typeof Start.persistIssueEngagementOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/engagement", {
      body: data,
    })
  )
}
