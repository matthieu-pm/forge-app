import {
  savedViewDefinitionSchema,
  savedViewIdentitySchema,
} from "./saved-view-contract"
import type { SavedViewDefinition } from "./saved-view-contract"
import { createServerFn } from "@tanstack/react-start"
import { browserSavedViewMutationSchema } from "./saved-view-contract"
import { provideStart } from "@/lib/server-transport/transport"
import {
  loadSavedViews,
  persistSavedView,
  loadViewProjects,
  loadViewProjectQuery,
} from "./saved-view-functions"

export const projectQueryInputSchema = savedViewIdentitySchema
  .extend({ definition: savedViewDefinitionSchema })
  .strict()

export async function queryProjectsForSession(data: {
  workspaceId: string
  sessionId: string
  definition: SavedViewDefinition
}) {
  const [
    { getRequest, setResponseHeader },
    { requireSessionActor },
    { queryViewProjects },
  ] = await Promise.all([
    import("@tanstack/react-start/server"),
    import("@/adapters/auth/session-actor.server"),
    import("@/application/views/saved-views.server"),
  ])
  setResponseHeader("Cache-Control", "private, no-store")
  const actor = await requireSessionActor(getRequest())
  if (
    actor.workspaceId !== data.workspaceId ||
    actor.authentication.kind !== "session" ||
    actor.authentication.sessionId !== data.sessionId
  )
    throw new Error("The active session changed.")
  return queryViewProjects(actor, data.definition)
}

export const loadSavedViewsOnStart = createServerFn({ method: "GET" })
  .validator(savedViewIdentitySchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      { readSavedViews },
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/views/saved-views.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    const actor = await requireSessionActor(getRequest())
    if (
      actor.workspaceId !== data.workspaceId ||
      actor.authentication.kind !== "session" ||
      actor.authentication.sessionId !== data.sessionId
    )
      throw new Error("The active session changed.")
    return JSON.stringify(await readSavedViews(actor))
  })

export const persistSavedViewOnStart = createServerFn({ method: "POST" })
  .validator(browserSavedViewMutationSchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      { mutateSavedView },
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/views/saved-views.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    const actor = await requireSessionActor(getRequest())
    if (
      actor.workspaceId !== data.workspaceId ||
      actor.authentication.kind !== "session" ||
      actor.authentication.sessionId !== data.sessionId
    )
      throw new Error("The active session changed.")
    return mutateSavedView(actor, data.commandKey, data.mutation)
  })

export const loadViewProjectsOnStart = createServerFn({ method: "GET" })
  .validator(projectQueryInputSchema)
  .handler(async ({ data }) =>
    JSON.stringify((await queryProjectsForSession(data)).projects)
  )

export const loadViewProjectQueryOnStart = createServerFn({ method: "GET" })
  .validator(projectQueryInputSchema)
  .handler(async ({ data }) =>
    JSON.stringify(await queryProjectsForSession(data))
  )

provideStart(loadSavedViews, loadSavedViewsOnStart)
provideStart(persistSavedView, persistSavedViewOnStart)
provideStart(loadViewProjects, loadViewProjectsOnStart)
provideStart(loadViewProjectQuery, loadViewProjectQueryOnStart)
