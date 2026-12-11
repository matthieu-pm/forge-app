import { createServerFn } from "@tanstack/react-start"
import { teamMutationInputSchema } from "@/lib/team-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadTeamThreadSummariesAccessOnStart = createServerFn({ method: "GET" })
  .validator(teamMutationInputSchema)
  .handler(async ({ data }) => {
    const [
      { getRequest: request },
      { requireSessionActor },
      { requireFeatureWrite },
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/features/features.server"),
    ])
    requireFeatureWrite(await requireSessionActor(request()), "threadSummaries")
    const [{ getRequest }, { getTeamThreadSummariesAccess }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/lib/team-thread-summaries-server"),
      ])
    return getTeamThreadSummariesAccess(getRequest(), data.slug)
  })
export const loadTeamThreadSummariesAccess = serverCall(
  loadTeamThreadSummariesAccessOnStart,
  loadTeamThreadSummariesAccessOnRust
)

async function loadTeamThreadSummariesAccessOnRust({
  data,
}: {
  data: CallData<typeof loadTeamThreadSummariesAccessOnStart>
}): Promise<CallResult<typeof loadTeamThreadSummariesAccessOnStart>> {
  return rustRequest(
    "GET",
    `/api/workspace/teams/${encodeURIComponent(data.slug.trim().toLowerCase())}/thread-summaries`
  )
}
