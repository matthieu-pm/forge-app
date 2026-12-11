import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./saved-view-functions.start"
export const loadSavedViews =
  serverCall<typeof Start.loadSavedViewsOnStart>(loadSavedViewsOnRust)
export const persistSavedView = serverCall<
  typeof Start.persistSavedViewOnStart
>(persistSavedViewOnRust)
export const loadViewProjects = serverCall<
  typeof Start.loadViewProjectsOnStart
>(loadViewProjectsOnRust)
export const loadViewProjectQuery = serverCall<
  typeof Start.loadViewProjectQueryOnStart
>(loadViewProjectQueryOnRust)

async function loadSavedViewsOnRust({
  data,
}: {
  data: CallData<typeof Start.loadSavedViewsOnStart>
}): Promise<CallResult<typeof Start.loadSavedViewsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/views/read", { body: data })
  )
}

async function persistSavedViewOnRust({
  data,
}: {
  data: CallData<typeof Start.persistSavedViewOnStart>
}): Promise<CallResult<typeof Start.persistSavedViewOnStart>> {
  return rustRequest("POST", "/api/workspace/views", { body: data })
}

async function loadViewProjectsOnRust({
  data,
}: {
  data: CallData<typeof Start.loadViewProjectsOnStart>
}): Promise<CallResult<typeof Start.loadViewProjectsOnStart>> {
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
  data: CallData<typeof Start.loadViewProjectQueryOnStart>
}): Promise<CallResult<typeof Start.loadViewProjectQueryOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/views/projects", { body: data })
  )
}
