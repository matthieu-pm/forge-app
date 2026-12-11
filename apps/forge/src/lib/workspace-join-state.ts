import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./workspace-join-state.start"
export const loadWorkspaceInvite = serverCall<
  typeof Start.loadWorkspaceInviteOnStart
>(loadWorkspaceInviteOnRust)
export const acceptWorkspaceInviteLink = serverCall<
  typeof Start.acceptWorkspaceInviteLinkOnStart
>(acceptWorkspaceInviteLinkOnRust)
export const loadApprovedDomainWorkspace = serverCall<
  typeof Start.loadApprovedDomainWorkspaceOnStart
>(loadApprovedDomainWorkspaceOnRust)
export const acceptApprovedDomainWorkspace = serverCall<
  typeof Start.acceptApprovedDomainWorkspaceOnStart
>(acceptApprovedDomainWorkspaceOnRust)

async function loadWorkspaceInviteOnRust({
  data,
}: {
  data: CallData<typeof Start.loadWorkspaceInviteOnStart>
}): Promise<CallResult<typeof Start.loadWorkspaceInviteOnStart>> {
  return rustRequest("GET", "/api/workspace/invite-preview", {
    query: { token: data.token },
  })
}

async function acceptWorkspaceInviteLinkOnRust({
  data,
}: {
  data: CallData<typeof Start.acceptWorkspaceInviteLinkOnStart>
}): Promise<CallResult<typeof Start.acceptWorkspaceInviteLinkOnStart>> {
  return rustRequest("POST", "/api/workspace/join-invite", {
    body: { token: data.token },
  })
}

async function loadApprovedDomainWorkspaceOnRust(): Promise<
  CallResult<typeof Start.loadApprovedDomainWorkspaceOnStart>
> {
  return rustRequest("GET", "/api/workspace/approved-domain")
}

async function acceptApprovedDomainWorkspaceOnRust({
  data,
}: {
  data: CallData<typeof Start.acceptApprovedDomainWorkspaceOnStart>
}): Promise<CallResult<typeof Start.acceptApprovedDomainWorkspaceOnStart>> {
  return rustRequest("POST", "/api/workspace/join-domain", {
    body: { workspaceId: data.workspaceId },
  })
}
