import { createServerFn } from "@tanstack/react-start"

import { workspaceSecurityCommandSchema } from "@/application/workspace-security/security-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadWorkspaceSecurityOnStart = createServerFn({ method: "GET" }).handler(
  async () => {
    const [{ getRequest }, { getWorkspaceSecurityForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/security-server"),
      ])

    return getWorkspaceSecurityForRequest(getRequest())
  }
)
export const loadWorkspaceSecurity = serverCall(
  loadWorkspaceSecurityOnStart,
  loadWorkspaceSecurityOnRust
)

const mutateWorkspaceSecurityOnStart = createServerFn({ method: "POST" })
  .validator(workspaceSecurityCommandSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { executeWorkspaceSecurityForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/security-server"),
      ])

    return executeWorkspaceSecurityForRequest(getRequest(), data)
  })
export const mutateWorkspaceSecurity = serverCall(
  mutateWorkspaceSecurityOnStart,
  mutateWorkspaceSecurityOnRust
)

async function loadWorkspaceSecurityOnRust(): Promise<
  CallResult<typeof loadWorkspaceSecurityOnStart>
> {
  return rustRequest("GET", "/api/workspace/security")
}

async function mutateWorkspaceSecurityOnRust({
  data,
}: {
  data: CallData<typeof mutateWorkspaceSecurityOnStart>
}): Promise<CallResult<typeof mutateWorkspaceSecurityOnStart>> {
  return rustRequest("POST", "/api/workspace/security", { body: data })
}
