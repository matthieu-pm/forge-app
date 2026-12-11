import {
  serverCall,
  rustCommand,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./recurring-issue-state.start"
export const loadRecurringIssues = serverCall<
  typeof Start.loadRecurringIssuesOnStart
>(loadRecurringIssuesOnRust)
export const saveRecurringIssue = serverCall<
  typeof Start.saveRecurringIssueOnStart
>(saveRecurringIssueOnRust)
export const deleteRecurringIssue = serverCall<
  typeof Start.deleteRecurringIssueOnStart
>(deleteRecurringIssueOnRust)

async function loadRecurringIssuesOnRust({
  data,
}: {
  data: CallData<typeof Start.loadRecurringIssuesOnStart>
}): Promise<CallResult<typeof Start.loadRecurringIssuesOnStart>> {
  return rustCommand("/api/workspace/recurring-issues/read", data)
}

async function saveRecurringIssueOnRust({
  data,
}: {
  data: CallData<typeof Start.saveRecurringIssueOnStart>
}): Promise<CallResult<typeof Start.saveRecurringIssueOnStart>> {
  return rustRequest("POST", "/api/workspace/recurring-issues/save", {
    body: data,
  })
}

async function deleteRecurringIssueOnRust({
  data,
}: {
  data: CallData<typeof Start.deleteRecurringIssueOnStart>
}): Promise<CallResult<typeof Start.deleteRecurringIssueOnStart>> {
  return rustCommand("/api/workspace/recurring-issues/delete", data)
}
