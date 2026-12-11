import { createServerFn } from "@tanstack/react-start"
import { z } from "zod"
import { workspaceInviteTokenSchema } from "@/application/workspace-security/workspace-join-contract"
import { provideStart } from "@/lib/server-transport/transport"
import {
  loadWorkspaceInvite,
  acceptWorkspaceInviteLink,
  loadApprovedDomainWorkspace,
  acceptApprovedDomainWorkspace,
} from "./workspace-join-state"

export const loadWorkspaceInviteOnStart = createServerFn({ method: "GET" })
  .validator(workspaceInviteTokenSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { previewWorkspaceInviteForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/workspace-join-server"),
      ])
    return previewWorkspaceInviteForRequest(getRequest(), data.token)
  })

export const acceptWorkspaceInviteLinkOnStart = createServerFn({
  method: "POST",
})
  .validator(workspaceInviteTokenSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { joinWorkspaceInviteForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/workspace-join-server"),
      ])
    return joinWorkspaceInviteForRequest(getRequest(), data.token)
  })

export const loadApprovedDomainWorkspaceOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const [{ getRequest }, { findApprovedDomainWorkspaceForRequest }] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/workspace-join-server"),
    ])
  return findApprovedDomainWorkspaceForRequest(getRequest())
})

export const acceptApprovedDomainWorkspaceOnStart = createServerFn({
  method: "POST",
})
  .validator(z.object({ workspaceId: z.string().min(1) }).strict())
  .handler(async ({ data }) => {
    const [{ getRequest }, { joinApprovedDomainWorkspaceForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/workspace-join-server"),
      ])
    return joinApprovedDomainWorkspaceForRequest(getRequest(), data.workspaceId)
  })

provideStart(loadWorkspaceInvite, loadWorkspaceInviteOnStart)
provideStart(acceptWorkspaceInviteLink, acceptWorkspaceInviteLinkOnStart)
provideStart(loadApprovedDomainWorkspace, loadApprovedDomainWorkspaceOnStart)
provideStart(
  acceptApprovedDomainWorkspace,
  acceptApprovedDomainWorkspaceOnStart
)
