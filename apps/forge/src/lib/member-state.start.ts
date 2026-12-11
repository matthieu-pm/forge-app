import { createServerFn } from "@tanstack/react-start"
import {
  inviteWorkspaceMemberInputSchema,
  manageWorkspaceAccessInputSchema,
  retryInvitationDeliveryInputSchema,
} from "@/lib/member-contract"
import { provideStart } from "@/lib/server-transport/transport"
import {
  loadWorkspaceAccess,
  inviteWorkspaceMember,
  manageWorkspaceAccess,
  retryInvitationDelivery,
} from "./member-state"

export const loadWorkspaceAccessOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const [{ getRequest }, { getWorkspaceAccessForRequest }] = await Promise.all([
    import("@tanstack/react-start/server"),
    import("@/lib/member-server"),
  ])

  return getWorkspaceAccessForRequest(getRequest())
})

export const inviteWorkspaceMemberOnStart = createServerFn({ method: "POST" })
  .validator(inviteWorkspaceMemberInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { inviteWorkspaceMemberForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/member-server"),
      ])

    return inviteWorkspaceMemberForRequest(getRequest(), data)
  })

export const manageWorkspaceAccessOnStart = createServerFn({ method: "POST" })
  .validator(manageWorkspaceAccessInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { manageWorkspaceAccessForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/member-server"),
      ])

    return manageWorkspaceAccessForRequest(getRequest(), data)
  })

export const retryInvitationDeliveryOnStart = createServerFn({ method: "POST" })
  .validator(retryInvitationDeliveryInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { retryInvitationDeliveryForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/member-server"),
      ])

    return retryInvitationDeliveryForRequest(getRequest(), data)
  })

provideStart(loadWorkspaceAccess, loadWorkspaceAccessOnStart)
provideStart(inviteWorkspaceMember, inviteWorkspaceMemberOnStart)
provideStart(manageWorkspaceAccess, manageWorkspaceAccessOnStart)
provideStart(retryInvitationDelivery, retryInvitationDeliveryOnStart)
