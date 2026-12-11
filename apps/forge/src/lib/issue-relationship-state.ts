import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./issue-relationship-state.start"
export const loadIssueRelationships = serverCall<
  typeof Start.loadIssueRelationshipsOnStart
>(loadIssueRelationshipsOnRust)
export const persistIssueRelationship = serverCall<
  typeof Start.persistIssueRelationshipOnStart
>(persistIssueRelationshipOnRust)
export const searchIssueRelationships = serverCall<
  typeof Start.searchIssueRelationshipsOnStart
>(searchIssueRelationshipsOnRust)

async function loadIssueRelationshipsOnRust({
  data,
}: {
  data: CallData<typeof Start.loadIssueRelationshipsOnStart>
}): Promise<CallResult<typeof Start.loadIssueRelationshipsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/relationships", {
      body: data,
    })
  )
}

async function persistIssueRelationshipOnRust({
  data,
}: {
  data: CallData<typeof Start.persistIssueRelationshipOnStart>
}): Promise<CallResult<typeof Start.persistIssueRelationshipOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/relationship", {
      body: data,
    })
  )
}

async function searchIssueRelationshipsOnRust({
  data,
}: {
  data: CallData<typeof Start.searchIssueRelationshipsOnStart>
}): Promise<CallResult<typeof Start.searchIssueRelationshipsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/relationship-search", {
      body: data,
    })
  )
}
