import { createServerFn } from "@tanstack/react-start"
import {
  addTeamMembersSchema,
  teamMemberQuerySchema,
} from "@/lib/team-member-contract"
import {
  serverCall,
  inBand,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadTeamMembersOnStart = createServerFn({ method: "GET" })
  .validator(teamMemberQuerySchema)
  .handler(async ({ data }) => {
    const [
      { getRequest },
      { requireSessionActor },
      { getTeamMemberDirectory },
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/teams/team-members.server"),
    ])
    return getTeamMemberDirectory(
      await requireSessionActor(getRequest()),
      data.slug
    )
  })
export const loadTeamMembers = serverCall(
  loadTeamMembersOnStart,
  loadTeamMembersOnRust
)

const addTeamMembersOnStart = createServerFn({ method: "POST" })
  .validator(addTeamMembersSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { requireSessionActor }, application] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/adapters/auth/session-actor.server"),
        import("@/application/teams/team-members.server"),
      ])
    return application.addTeamMembers(
      await requireSessionActor(getRequest()),
      data
    )
  })
export const addTeamMembers = serverCall(
  addTeamMembersOnStart,
  addTeamMembersOnRust
)

function membersPath(slug: string) {
  return `/api/workspace/teams/${encodeURIComponent(slug.trim().toLowerCase())}/members`
}

async function loadTeamMembersOnRust({
  data,
}: {
  data: CallData<typeof loadTeamMembersOnStart>
}): Promise<CallResult<typeof loadTeamMembersOnStart>> {
  return rustRequest("GET", membersPath(data.slug))
}

async function addTeamMembersOnRust({
  data,
}: {
  data: CallData<typeof addTeamMembersOnStart>
}): Promise<CallResult<typeof addTeamMembersOnStart>> {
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
