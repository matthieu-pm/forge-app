import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./canonical-issue-state.start"
export const loadCanonicalIssues = serverCall<
  typeof Start.loadCanonicalIssuesOnStart
>(loadCanonicalIssuesOnRust)
export const persistCanonicalIssue = serverCall<
  typeof Start.persistCanonicalIssueOnStart
>(persistCanonicalIssueOnRust)
export const persistCanonicalIssueEdits = serverCall<
  typeof Start.persistCanonicalIssueEditsOnStart
>(persistCanonicalIssueEditsOnRust)
export const loadIssueQuery =
  serverCall<typeof Start.loadIssueQueryOnStart>(loadIssueQueryOnRust)
export const loadIssueDetail = serverCall<typeof Start.loadIssueDetailOnStart>(
  loadIssueDetailOnRust
)

async function loadCanonicalIssuesOnRust(): Promise<
  CallResult<typeof Start.loadCanonicalIssuesOnStart>
> {
  return JSON.stringify(
    await rustRequest("GET", "/api/workspace/issues", {
      query: { metadataOnly: true },
    })
  )
}

async function persistCanonicalIssueOnRust({
  data,
}: {
  data: CallData<typeof Start.persistCanonicalIssueOnStart>
}): Promise<CallResult<typeof Start.persistCanonicalIssueOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues", { body: data })
  )
}

async function persistCanonicalIssueEditsOnRust({
  data,
}: {
  data: CallData<typeof Start.persistCanonicalIssueEditsOnStart>
}): Promise<CallResult<typeof Start.persistCanonicalIssueEditsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/edit", { body: data })
  )
}

async function loadIssueQueryOnRust({
  data,
}: {
  data: CallData<typeof Start.loadIssueQueryOnStart>
}): Promise<CallResult<typeof Start.loadIssueQueryOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/query", { body: data })
  )
}

async function loadIssueDetailOnRust({
  data,
}: {
  data: CallData<typeof Start.loadIssueDetailOnStart>
}): Promise<CallResult<typeof Start.loadIssueDetailOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/detail", { body: data })
  )
}
