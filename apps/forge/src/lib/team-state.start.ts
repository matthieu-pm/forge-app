import { createServerFn } from "@tanstack/react-start"
import {
  createTeamInputSchema,
  deleteTeamInputSchema,
  teamLifecycleSchema,
  teamMutationInputSchema,
  updateTeamInputSchema,
} from "@/lib/team-contract"
import { provideStart } from "@/lib/server-transport/transport"
import {
  createTeam,
  loadTeams,
  loadTeamDirectory,
  getTeam,
  getTeamRouteState,
  deleteTeam,
  restoreTeam,
  leaveTeam,
  updateTeam,
  joinTeam,
} from "./team-state"

export const createTeamOnStart = createServerFn({ method: "POST" })
  .validator(createTeamInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { createTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return createTeamForRequest(getRequest(), data)
  })

export const loadTeamsOnStart = createServerFn({ method: "GET" }).handler(
  async () => {
    const [{ getRequest }, { listTeamsForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return listTeamsForRequest(getRequest())
  }
)

export const loadTeamDirectoryOnStart = createServerFn({ method: "GET" })
  .validator(teamLifecycleSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { getTeamDirectoryForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return getTeamDirectoryForRequest(getRequest(), data)
  })

export const getTeamOnStart = createServerFn({ method: "GET" })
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

export const getTeamRouteStateOnStart = createServerFn({ method: "GET" })
  .validator((input: { slug: string }) => ({
    slug: input.slug.trim().toLowerCase(),
  }))
  .handler(async ({ data }) => {
    const [{ getRequest }, { getTeamRouteStateForRequest }] = await Promise.all(
      [import("@tanstack/react-start/server"), import("@/lib/team-server")]
    )

    return getTeamRouteStateForRequest(getRequest(), data.slug)
  })

export const deleteTeamOnStart = createServerFn({ method: "POST" })
  .validator(deleteTeamInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { deleteTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return deleteTeamForRequest(getRequest(), data)
  })

export const restoreTeamOnStart = createServerFn({ method: "POST" })
  .validator(teamMutationInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { restoreTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return restoreTeamForRequest(getRequest(), data)
  })

export const leaveTeamOnStart = createServerFn({ method: "POST" })
  .validator(teamMutationInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { leaveTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return leaveTeamForRequest(getRequest(), data)
  })

export const updateTeamOnStart = createServerFn({ method: "POST" })
  .validator(updateTeamInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { updateTeamForRequest }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/team-server"),
    ])

    return updateTeamForRequest(getRequest(), data)
  })

export const joinTeamOnStart = createServerFn({ method: "POST" })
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

provideStart(createTeam, createTeamOnStart)
provideStart(loadTeams, loadTeamsOnStart)
provideStart(loadTeamDirectory, loadTeamDirectoryOnStart)
provideStart(getTeam, getTeamOnStart)
provideStart(getTeamRouteState, getTeamRouteStateOnStart)
provideStart(deleteTeam, deleteTeamOnStart)
provideStart(restoreTeam, restoreTeamOnStart)
provideStart(leaveTeam, leaveTeamOnStart)
provideStart(updateTeam, updateTeamOnStart)
provideStart(joinTeam, joinTeamOnStart)
