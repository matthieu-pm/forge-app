import { createServerFn } from "@tanstack/react-start"
import { protectedSessionEpoch } from "./protected-session"

import {
  createTeamInputSchema,
  deleteTeamInputSchema,
  teamLifecycleSchema,
  teamMutationInputSchema,
  updateTeamInputSchema,
} from "@/lib/team-contract"
import {
  serverCall,
  ServerCallError,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const createTeamOnStart = createServerFn({ method: "POST" })
  .validator(createTeamInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { createTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return createTeamForRequest(getRequest(), data)
  })
export const createTeam = serverCall(createTeamOnStart, createTeamOnRust)

const loadTeamsOnStart = createServerFn({ method: "GET" }).handler(async () => {
  const [{ getRequest }, { listTeamsForRequest }] = await Promise.all([
    import("@tanstack/react-start/server"),
    import("@/lib/team-server"),
  ])

  return listTeamsForRequest(getRequest())
})
export const loadTeams = serverCall(loadTeamsOnStart, loadTeamsOnRust)

const loadTeamDirectoryOnStart = createServerFn({ method: "GET" })
  .validator(teamLifecycleSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { getTeamDirectoryForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return getTeamDirectoryForRequest(getRequest(), data)
  })
export const loadTeamDirectory = serverCall(
  loadTeamDirectoryOnStart,
  loadTeamDirectoryOnRust
)

type TeamList = Awaited<ReturnType<typeof loadTeams>>

let pendingTeamEpoch = -1
let pendingClientTeamList: Promise<TeamList> | undefined

export function listTeams(): Promise<TeamList> {
  if (typeof window === "undefined") {
    return loadTeams()
  }

  const epoch = protectedSessionEpoch()
  if (pendingClientTeamList && pendingTeamEpoch === epoch) {
    return pendingClientTeamList
  }

  const request = loadTeams().finally(() => {
    if (pendingClientTeamList === request) {
      pendingClientTeamList = undefined
    }
  })
  pendingTeamEpoch = epoch
  pendingClientTeamList = request
  return request
}

const getTeamOnStart = createServerFn({ method: "GET" })
  .validator((input: { slug: string }) => ({
    slug: input.slug.trim().toLowerCase(),
  }))
  .handler(async ({ data }) => {
    const [{ getRequest }, { getTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return getTeamForRequest(getRequest(), data.slug)
  })
export const getTeam = serverCall(getTeamOnStart, getTeamOnRust)

const getTeamRouteStateOnStart = createServerFn({ method: "GET" })
  .validator((input: { slug: string }) => ({
    slug: input.slug.trim().toLowerCase(),
  }))
  .handler(async ({ data }) => {
    const [{ getRequest }, { getTeamRouteStateForRequest }] = await Promise.all(
      [import("@tanstack/react-start/server"), import("@/lib/team-server")]
    )

    return getTeamRouteStateForRequest(getRequest(), data.slug)
  })
export const getTeamRouteState = serverCall(
  getTeamRouteStateOnStart,
  getTeamRouteStateOnRust
)

const deleteTeamOnStart = createServerFn({ method: "POST" })
  .validator(deleteTeamInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { deleteTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return deleteTeamForRequest(getRequest(), data)
  })
export const deleteTeam = serverCall(deleteTeamOnStart, deleteTeamOnRust)

const restoreTeamOnStart = createServerFn({ method: "POST" })
  .validator(teamMutationInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { restoreTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return restoreTeamForRequest(getRequest(), data)
  })
export const restoreTeam = serverCall(restoreTeamOnStart, restoreTeamOnRust)

const leaveTeamOnStart = createServerFn({ method: "POST" })
  .validator(teamMutationInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { leaveTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return leaveTeamForRequest(getRequest(), data)
  })
export const leaveTeam = serverCall(leaveTeamOnStart, leaveTeamOnRust)

const updateTeamOnStart = createServerFn({ method: "POST" })
  .validator(updateTeamInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { updateTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return updateTeamForRequest(getRequest(), data)
  })
export const updateTeam = serverCall(updateTeamOnStart, updateTeamOnRust)

const joinTeamOnStart = createServerFn({ method: "POST" })
  .validator(teamMutationInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { requireSessionActor }, application] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/adapters/auth/session-actor.server"),
        import("@/application/teams/teams.server"),
      ])
    return application.joinTeam(await requireSessionActor(getRequest()), {
      slug: data.slug,
    })
  })
export const joinTeam = serverCall(joinTeamOnStart, joinTeamOnRust)

function teamPath(slug: string, action = "") {
  return `/api/workspace/teams/${encodeURIComponent(slug.trim().toLowerCase())}${action}`
}

/** The access result team-server returns when the session check refuses. */
async function teamAccess<T>(call: Promise<T>, action: string) {
  try {
    return await call
  } catch (error) {
    if (
      !(error instanceof ServerCallError) ||
      (error.status !== 401 && error.status !== 403)
    )
      throw error
    const code =
      error.status === 401
        ? ("UNAUTHENTICATED" as const)
        : ("FORBIDDEN" as const)
    return {
      ok: false as const,
      code,
      message:
        code === "UNAUTHENTICATED"
          ? `Sign in before ${action} a team.`
          : "You do not have access to this workspace.",
    }
  }
}

async function createTeamOnRust({
  data,
}: {
  data: CallData<typeof createTeamOnStart>
}): Promise<CallResult<typeof createTeamOnStart>> {
  return teamAccess(
    rustRequest<CallResult<typeof createTeamOnStart>>(
      "POST",
      "/api/workspace/teams",
      { body: data }
    ),
    "creating"
  )
}

type TeamPage = {
  items: CallResult<typeof loadTeamsOnStart>
  nextCursor: string | null
}

async function loadTeamsOnRust(): Promise<CallResult<typeof loadTeamsOnStart>> {
  const items: CallResult<typeof loadTeamsOnStart> = []
  let cursor: string | null = null
  do {
    const page: TeamPage = await rustRequest<TeamPage>(
      "GET",
      "/api/workspace/teams",
      { query: { cursor } }
    )
    items.push(...page.items)
    cursor = page.nextCursor
  } while (cursor)
  return items
}

async function loadTeamDirectoryOnRust({
  data,
}: {
  data: CallData<typeof loadTeamDirectoryOnStart>
}): Promise<CallResult<typeof loadTeamDirectoryOnStart>> {
  return rustRequest("GET", "/api/workspace/team-directory", {
    query: { lifecycle: data },
  })
}

async function getTeamOnRust({
  data,
}: {
  data: CallData<typeof getTeamOnStart>
}): Promise<CallResult<typeof getTeamOnStart>> {
  return rustRequest("GET", teamPath(data.slug))
}

async function getTeamRouteStateOnRust({
  data,
}: {
  data: CallData<typeof getTeamRouteStateOnStart>
}): Promise<CallResult<typeof getTeamRouteStateOnStart>> {
  return rustRequest("GET", teamPath(data.slug, "/route-state"))
}

async function deleteTeamOnRust({
  data,
}: {
  data: CallData<typeof deleteTeamOnStart>
}): Promise<CallResult<typeof deleteTeamOnStart>> {
  return teamAccess(
    rustRequest<CallResult<typeof deleteTeamOnStart>>(
      "POST",
      teamPath(data.slug, "/archive"),
      { body: { confirmationName: data.confirmationName } }
    ),
    "deleting"
  )
}

async function restoreTeamOnRust({
  data,
}: {
  data: CallData<typeof restoreTeamOnStart>
}): Promise<CallResult<typeof restoreTeamOnStart>> {
  return teamAccess(
    rustRequest<CallResult<typeof restoreTeamOnStart>>(
      "POST",
      teamPath(data.slug, "/restore")
    ),
    "restoring"
  )
}

async function leaveTeamOnRust({
  data,
}: {
  data: CallData<typeof leaveTeamOnStart>
}): Promise<CallResult<typeof leaveTeamOnStart>> {
  return teamAccess(
    rustRequest<CallResult<typeof leaveTeamOnStart>>(
      "POST",
      teamPath(data.slug, "/leave")
    ),
    "leaving"
  )
}

async function updateTeamOnRust({
  data,
}: {
  data: CallData<typeof updateTeamOnStart>
}): Promise<CallResult<typeof updateTeamOnStart>> {
  return teamAccess(
    rustRequest<CallResult<typeof updateTeamOnStart>>(
      "POST",
      teamPath(data.slug),
      { body: { settings: data.settings } }
    ),
    "updating"
  )
}

async function joinTeamOnRust({
  data,
}: {
  data: CallData<typeof joinTeamOnStart>
}): Promise<CallResult<typeof joinTeamOnStart>> {
  return rustRequest("POST", teamPath(data.slug, "/join"))
}
