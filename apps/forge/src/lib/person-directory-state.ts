import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./person-directory-state.start"
export const loadPersonDirectory = serverCall<
  typeof Start.loadPersonDirectoryOnStart
>(loadPersonDirectoryOnRust)

async function loadPersonDirectoryOnRust({
  data,
}: {
  data: CallData<typeof Start.loadPersonDirectoryOnStart>
}): Promise<CallResult<typeof Start.loadPersonDirectoryOnStart>> {
  return rustRequest("POST", "/api/workspace/people", {
    body: { workspaceId: data.workspaceId, sessionId: data.sessionId },
  })
}
