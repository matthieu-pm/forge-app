import { createServerFn } from "@tanstack/react-start"

import { z } from "zod"
import { workspaceInviteTokenSchema } from "@/application/workspace-security/workspace-join-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadWorkspaceInviteOnStart = createServerFn({ method: "GET" })
  .validator(workspaceInviteTokenSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { previewWorkspaceInviteForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/workspace-join-server"),
      ])
    return previewWorkspaceInviteForRequest(getRequest(), data.token)
  })
export const loadWorkspaceInvite = serverCall(
  loadWorkspaceInviteOnStart,
  loadWorkspaceInviteOnRust
)

const acceptWorkspaceInviteLinkOnStart = createServerFn({ method: "POST" })
  .validator(workspaceInviteTokenSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { joinWorkspaceInviteForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/workspace-join-server"),
      ])
    return joinWorkspaceInviteForRequest(getRequest(), data.token)
  })
export const acceptWorkspaceInviteLink = serverCall(
  acceptWorkspaceInviteLinkOnStart,
  acceptWorkspaceInviteLinkOnRust
)

const loadApprovedDomainWorkspaceOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const [{ getRequest }, { findApprovedDomainWorkspaceForRequest }] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/workspace-join-server"),
    ])
  return findApprovedDomainWorkspaceForRequest(getRequest())
})
export const loadApprovedDomainWorkspace = serverCall(
  loadApprovedDomainWorkspaceOnStart,
  loadApprovedDomainWorkspaceOnRust
)

const acceptApprovedDomainWorkspaceOnStart = createServerFn({ method: "POST" })
  .validator(z.object({ workspaceId: z.string().min(1) }).strict())
  .handler(async ({ data }) => {
    const [{ getRequest }, { joinApprovedDomainWorkspaceForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/workspace-join-server"),
      ])
    return joinApprovedDomainWorkspaceForRequest(getRequest(), data.workspaceId)
  })
export const acceptApprovedDomainWorkspace = serverCall(
  acceptApprovedDomainWorkspaceOnStart,
  acceptApprovedDomainWorkspaceOnRust
)

async function loadWorkspaceInviteOnRust({
  data,
}: {
  data: CallData<typeof loadWorkspaceInviteOnStart>
}): Promise<CallResult<typeof loadWorkspaceInviteOnStart>> {
  return rustRequest("GET", "/api/workspace/invite-preview", {
    query: { token: data.token },
  })
}

async function acceptWorkspaceInviteLinkOnRust({
  data,
}: {
  data: CallData<typeof acceptWorkspaceInviteLinkOnStart>
}): Promise<CallResult<typeof acceptWorkspaceInviteLinkOnStart>> {
  return rustRequest("POST", "/api/workspace/join-invite", {
    body: { token: data.token },
  })
}

async function loadApprovedDomainWorkspaceOnRust(): Promise<
  CallResult<typeof loadApprovedDomainWorkspaceOnStart>
> {
  return rustRequest("GET", "/api/workspace/approved-domain")
}

async function acceptApprovedDomainWorkspaceOnRust({
  data,
}: {
  data: CallData<typeof acceptApprovedDomainWorkspaceOnStart>
}): Promise<CallResult<typeof acceptApprovedDomainWorkspaceOnStart>> {
  return rustRequest("POST", "/api/workspace/join-domain", {
    body: { workspaceId: data.workspaceId },
  })
}
