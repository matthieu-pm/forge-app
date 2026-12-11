import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./issue-history-state.start"
export const loadIssueHistory = serverCall<
  typeof Start.loadIssueHistoryOnStart
>(loadIssueHistoryOnRust)

async function loadIssueHistoryOnRust({
  data,
}: {
  data: CallData<typeof Start.loadIssueHistoryOnStart>
}): Promise<CallResult<typeof Start.loadIssueHistoryOnStart>> {
  return rustRequest("POST", "/api/workspace/issues/history", { body: data })
}
