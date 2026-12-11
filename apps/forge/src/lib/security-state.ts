import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./security-state.start"
export const loadWorkspaceSecurity = serverCall<
  typeof Start.loadWorkspaceSecurityOnStart
>(loadWorkspaceSecurityOnRust)
export const mutateWorkspaceSecurity = serverCall<
  typeof Start.mutateWorkspaceSecurityOnStart
>(mutateWorkspaceSecurityOnRust)

async function loadWorkspaceSecurityOnRust(): Promise<
  CallResult<typeof Start.loadWorkspaceSecurityOnStart>
> {
  return rustRequest("GET", "/api/workspace/security")
}

async function mutateWorkspaceSecurityOnRust({
  data,
}: {
  data: CallData<typeof Start.mutateWorkspaceSecurityOnStart>
}): Promise<CallResult<typeof Start.mutateWorkspaceSecurityOnStart>> {
  return rustRequest("POST", "/api/workspace/security", { body: data })
}
