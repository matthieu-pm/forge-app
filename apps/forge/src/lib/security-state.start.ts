import { createServerFn } from "@tanstack/react-start"
import { workspaceSecurityCommandSchema } from "@/application/workspace-security/security-contract"
import { provideStart } from "@/lib/server-transport/transport"
import {
  loadWorkspaceSecurity,
  mutateWorkspaceSecurity,
} from "./security-state"

export const loadWorkspaceSecurityOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const [{ getRequest }, { getWorkspaceSecurityForRequest }] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/security-server"),
    ])

  return getWorkspaceSecurityForRequest(getRequest())
})

export const mutateWorkspaceSecurityOnStart = createServerFn({ method: "POST" })
  .validator(workspaceSecurityCommandSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { executeWorkspaceSecurityForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/security-server"),
      ])

    return executeWorkspaceSecurityForRequest(getRequest(), data)
  })

provideStart(loadWorkspaceSecurity, loadWorkspaceSecurityOnStart)
provideStart(mutateWorkspaceSecurity, mutateWorkspaceSecurityOnStart)
