import {
  serverCall,
  inBand,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./member-state.start"
export const loadWorkspaceAccess = serverCall<
  typeof Start.loadWorkspaceAccessOnStart
>(loadWorkspaceAccessOnRust)
export const inviteWorkspaceMember = serverCall<
  typeof Start.inviteWorkspaceMemberOnStart
>(inviteWorkspaceMemberOnRust)
export const manageWorkspaceAccess = serverCall<
  typeof Start.manageWorkspaceAccessOnStart
>(manageWorkspaceAccessOnRust)
export const retryInvitationDelivery = serverCall<
  typeof Start.retryInvitationDeliveryOnStart
>(retryInvitationDeliveryOnRust)

async function loadWorkspaceAccessOnRust(): Promise<
  CallResult<typeof Start.loadWorkspaceAccessOnStart>
> {
  return rustRequest("GET", "/api/workspace/members")
}

async function inviteWorkspaceMemberOnRust({
  data,
}: {
  data: CallData<typeof Start.inviteWorkspaceMemberOnStart>
}): Promise<CallResult<typeof Start.inviteWorkspaceMemberOnStart>> {
  return inBand(
    rustRequest<CallResult<typeof Start.inviteWorkspaceMemberOnStart>>(
      "POST",
      "/api/workspace/invitations",
      { body: { email: data.email, role: data.role } }
    ),
    (error) => ({ ok: false as const, message: error.detail })
  )
}

type Delivery = Extract<
  CallResult<typeof Start.inviteWorkspaceMemberOnStart>,
  { ok: true }
>["delivery"]

async function manageWorkspaceAccessOnRust({
  data,
}: {
  data: CallData<typeof Start.manageWorkspaceAccessOnStart>
}): Promise<CallResult<typeof Start.manageWorkspaceAccessOnStart>> {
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
  data: CallData<typeof Start.retryInvitationDeliveryOnStart>
}): Promise<CallResult<typeof Start.retryInvitationDeliveryOnStart>> {
  return inBand(
    rustRequest<CallResult<typeof Start.retryInvitationDeliveryOnStart>>(
      "POST",
      "/api/workspace/invitations/retry",
      { body: { businessRunId: data.businessRunId } }
    ),
    (error) => ({ ok: false as const, message: error.detail })
  )
}
