import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./issue-definition-state.start"
export const loadIssueDefinitions = serverCall<
  typeof Start.loadIssueDefinitionsOnStart
>(loadIssueDefinitionsOnRust)
export const persistIssueDefinitions = serverCall<
  typeof Start.persistIssueDefinitionsOnStart
>(persistIssueDefinitionsOnRust)

async function loadIssueDefinitionsOnRust(): Promise<
  CallResult<typeof Start.loadIssueDefinitionsOnStart>
> {
  return rustRequest("GET", "/api/workspace/issue-definitions")
}

async function persistIssueDefinitionsOnRust({
  data,
}: {
  data: CallData<typeof Start.persistIssueDefinitionsOnStart>
}): Promise<CallResult<typeof Start.persistIssueDefinitionsOnStart>> {
  return rustRequest("POST", "/api/workspace/issue-definitions", {
    body: data,
  })
}
