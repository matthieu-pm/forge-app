import {
  serverCall,
  inBand,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./team-member-state.start"
export const loadTeamMembers = serverCall<typeof Start.loadTeamMembersOnStart>(
  loadTeamMembersOnRust
)
export const addTeamMembers =
  serverCall<typeof Start.addTeamMembersOnStart>(addTeamMembersOnRust)

function membersPath(slug: string) {
  return `/api/workspace/teams/${encodeURIComponent(slug.trim().toLowerCase())}/members`
}

async function loadTeamMembersOnRust({
  data,
}: {
  data: CallData<typeof Start.loadTeamMembersOnStart>
}): Promise<CallResult<typeof Start.loadTeamMembersOnStart>> {
  return rustRequest("GET", membersPath(data.slug))
}

async function addTeamMembersOnRust({
  data,
}: {
  data: CallData<typeof Start.addTeamMembersOnStart>
}): Promise<CallResult<typeof Start.addTeamMembersOnStart>> {
  const result = await inBand(
    rustRequest<{ ok: true } | { ok: false; message: string }>(
      "POST",
      membersPath(data.slug),
      { body: { userIds: data.userIds } }
    ),
    (error) => {
      if (error.status !== 400) throw error
      return {
        ok: false as const,
        message: "Choose existing members of this workspace.",
      }
    }
  )
  return result.ok
    ? { ok: true as const }
    : { ok: false as const, message: result.message }
}
