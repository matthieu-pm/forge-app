import { createServerFn } from "@tanstack/react-start"
import {
  browserSavedViewMutationSchema,
  savedViewDefinitionSchema,
  savedViewIdentitySchema,
} from "./saved-view-contract"
import type { SavedViewDefinition } from "./saved-view-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadSavedViewsOnStart = createServerFn({ method: "GET" })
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
export const loadSavedViews = serverCall(
  loadSavedViewsOnStart,
  loadSavedViewsOnRust
)
const persistSavedViewOnStart = createServerFn({ method: "POST" })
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
export const persistSavedView = serverCall(
  persistSavedViewOnStart,
  persistSavedViewOnRust
)

const projectQueryInputSchema = savedViewIdentitySchema
  .extend({ definition: savedViewDefinitionSchema })
  .strict()

async function queryProjectsForSession(data: {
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

// Keep this name/file and array response for already deployed browser bundles.
const loadViewProjectsOnStart = createServerFn({ method: "GET" })
  .validator(projectQueryInputSchema)
  .handler(async ({ data }) =>
    JSON.stringify((await queryProjectsForSession(data)).projects)
  )
export const loadViewProjects = serverCall(
  loadViewProjectsOnStart,
  loadViewProjectsOnRust
)

// New callers opt into the authority metadata without changing the legacy RPC.
const loadViewProjectQueryOnStart = createServerFn({ method: "GET" })
  .validator(projectQueryInputSchema)
  .handler(async ({ data }) =>
    JSON.stringify(await queryProjectsForSession(data))
  )
export const loadViewProjectQuery = serverCall(
  loadViewProjectQueryOnStart,
  loadViewProjectQueryOnRust
)

async function loadSavedViewsOnRust({
  data,
}: {
  data: CallData<typeof loadSavedViewsOnStart>
}): Promise<CallResult<typeof loadSavedViewsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/views/read", { body: data })
  )
}

async function persistSavedViewOnRust({
  data,
}: {
  data: CallData<typeof persistSavedViewOnStart>
}): Promise<CallResult<typeof persistSavedViewOnStart>> {
  return rustRequest("POST", "/api/workspace/views", { body: data })
}

async function loadViewProjectsOnRust({
  data,
}: {
  data: CallData<typeof loadViewProjectsOnStart>
}): Promise<CallResult<typeof loadViewProjectsOnStart>> {
  const result = await rustRequest<{ projects: unknown }>(
    "POST",
    "/api/workspace/views/projects",
    { body: data }
  )
  return JSON.stringify(result.projects)
}

async function loadViewProjectQueryOnRust({
  data,
}: {
  data: CallData<typeof loadViewProjectQueryOnStart>
}): Promise<CallResult<typeof loadViewProjectQueryOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/views/projects", { body: data })
  )
}
