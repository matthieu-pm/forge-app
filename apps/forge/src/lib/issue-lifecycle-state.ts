import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./issue-lifecycle-state.start"
export const persistIssueLifecycle = serverCall<
  typeof Start.persistIssueLifecycleOnStart
>(persistIssueLifecycleOnRust)
export const loadInactiveIssues = serverCall<
  typeof Start.loadInactiveIssuesOnStart
>(loadInactiveIssuesOnRust)

async function persistIssueLifecycleOnRust({
  data,
}: {
  data: CallData<typeof Start.persistIssueLifecycleOnStart>
}): Promise<CallResult<typeof Start.persistIssueLifecycleOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/lifecycle", { body: data })
  )
}

async function loadInactiveIssuesOnRust({
  data,
}: {
  data: CallData<typeof Start.loadInactiveIssuesOnStart>
}): Promise<CallResult<typeof Start.loadInactiveIssuesOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/inactive", { body: data })
  )
}
