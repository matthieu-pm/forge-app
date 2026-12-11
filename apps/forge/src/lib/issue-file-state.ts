import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./issue-file-state.start"
export const persistIssueFiles = serverCall<
  typeof Start.persistIssueFilesOnStart
>(persistIssueFilesOnRust)

async function persistIssueFilesOnRust({
  data,
}: {
  data: CallData<typeof Start.persistIssueFilesOnStart>
}): Promise<CallResult<typeof Start.persistIssueFilesOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/files", { body: data })
  )
}
