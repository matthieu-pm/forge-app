import { createServerFn } from "@tanstack/react-start"

import {
  inviteWorkspaceMemberInputSchema,
  manageWorkspaceAccessInputSchema,
  retryInvitationDeliveryInputSchema,
} from "@/lib/member-contract"
import {
  serverCall,
  inBand,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadWorkspaceAccessOnStart = createServerFn({ method: "GET" }).handler(
  async () => {
    const [{ getRequest }, { getWorkspaceAccessForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/member-server"),
      ])

    return getWorkspaceAccessForRequest(getRequest())
  }
)
export const loadWorkspaceAccess = serverCall(
  loadWorkspaceAccessOnStart,
  loadWorkspaceAccessOnRust
)

const inviteWorkspaceMemberOnStart = createServerFn({ method: "POST" })
  .validator(inviteWorkspaceMemberInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { inviteWorkspaceMemberForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/member-server"),
      ])

    return inviteWorkspaceMemberForRequest(getRequest(), data)
  })
export const inviteWorkspaceMember = serverCall(
  inviteWorkspaceMemberOnStart,
  inviteWorkspaceMemberOnRust
)

const manageWorkspaceAccessOnStart = createServerFn({ method: "POST" })
  .validator(manageWorkspaceAccessInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { manageWorkspaceAccessForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/member-server"),
      ])

    return manageWorkspaceAccessForRequest(getRequest(), data)
  })
export const manageWorkspaceAccess = serverCall(
  manageWorkspaceAccessOnStart,
  manageWorkspaceAccessOnRust
)

const retryInvitationDeliveryOnStart = createServerFn({ method: "POST" })
  .validator(retryInvitationDeliveryInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { retryInvitationDeliveryForRequest }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/member-server"),
      ])

    return retryInvitationDeliveryForRequest(getRequest(), data)
  })
export const retryInvitationDelivery = serverCall(
  retryInvitationDeliveryOnStart,
  retryInvitationDeliveryOnRust
)

async function loadWorkspaceAccessOnRust(): Promise<
  CallResult<typeof loadWorkspaceAccessOnStart>
> {
  return rustRequest("GET", "/api/workspace/members")
}

async function inviteWorkspaceMemberOnRust({
  data,
}: {
  data: CallData<typeof inviteWorkspaceMemberOnStart>
}): Promise<CallResult<typeof inviteWorkspaceMemberOnStart>> {
  return inBand(
    rustRequest<CallResult<typeof inviteWorkspaceMemberOnStart>>(
      "POST",
      "/api/workspace/invitations",
      { body: { email: data.email, role: data.role } }
    ),
    (error) => ({ ok: false as const, message: error.detail })
  )
}

type Delivery = Extract<
  CallResult<typeof inviteWorkspaceMemberOnStart>,
  { ok: true }
>["delivery"]

async function manageWorkspaceAccessOnRust({
  data,
}: {
  data: CallData<typeof manageWorkspaceAccessOnStart>
}): Promise<CallResult<typeof manageWorkspaceAccessOnStart>> {
  return inBand(
    (async () => {
      switch (data.action) {
        case "update-role":
          await rustRequest("POST", "/api/workspace/members/change", {
            body: { memberId: data.memberId, role: data.role },
          })
          return { ok: true as const, delivery: undefined }
        case "remove-member":
          await rustRequest("POST", "/api/workspace/members/change", {
            body: { memberId: data.memberId },
          })
          return { ok: true as const, delivery: undefined }
        case "cancel-invitation":
          await rustRequest("POST", "/api/workspace/invitations/cancel", {
            body: { invitationId: data.invitationId },
          })
          return { ok: true as const, delivery: undefined }
        case "renew-invitation": {
          const { delivery } = await rustRequest<{ delivery: Delivery }>(
            "POST",
            "/api/workspace/invitations",
            { body: { email: data.email, role: data.role, resend: true } }
          )
          // The server function reports a delivery only for workflow runs.
          return {
            ok: true as const,
            delivery:
              delivery.state === "sent-synchronously" ? undefined : delivery,
          }
        }
      }
    })(),
    (error) => ({ ok: false as const, message: error.detail })
  )
}

async function retryInvitationDeliveryOnRust({
  data,
}: {
  data: CallData<typeof retryInvitationDeliveryOnStart>
}): Promise<CallResult<typeof retryInvitationDeliveryOnStart>> {
  return inBand(
    rustRequest<CallResult<typeof retryInvitationDeliveryOnStart>>(
      "POST",
      "/api/workspace/invitations/retry",
      { body: { businessRunId: data.businessRunId } }
    ),
    (error) => ({ ok: false as const, message: error.detail })
  )
}
