import { protectedSessionEpoch } from "./protected-session"

import {
  serverCall,
  ServerCallError,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./team-state.start"
export const createTeam =
  serverCall<typeof Start.createTeamOnStart>(createTeamOnRust)
export const loadTeams =
  serverCall<typeof Start.loadTeamsOnStart>(loadTeamsOnRust)
export const loadTeamDirectory = serverCall<
  typeof Start.loadTeamDirectoryOnStart
>(loadTeamDirectoryOnRust)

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
export const getTeam = serverCall<typeof Start.getTeamOnStart>(getTeamOnRust)
export const getTeamRouteState = serverCall<
  typeof Start.getTeamRouteStateOnStart
>(getTeamRouteStateOnRust)
export const deleteTeam =
  serverCall<typeof Start.deleteTeamOnStart>(deleteTeamOnRust)
export const restoreTeam =
  serverCall<typeof Start.restoreTeamOnStart>(restoreTeamOnRust)
export const leaveTeam =
  serverCall<typeof Start.leaveTeamOnStart>(leaveTeamOnRust)
export const updateTeam =
  serverCall<typeof Start.updateTeamOnStart>(updateTeamOnRust)
export const joinTeam = serverCall<typeof Start.joinTeamOnStart>(joinTeamOnRust)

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
  data: CallData<typeof Start.createTeamOnStart>
}): Promise<CallResult<typeof Start.createTeamOnStart>> {
  return teamAccess(
    rustRequest<CallResult<typeof Start.createTeamOnStart>>(
      "POST",
      "/api/workspace/teams",
      { body: data }
    ),
    "creating"
  )
}

type TeamPage = {
  items: CallResult<typeof Start.loadTeamsOnStart>
  nextCursor: string | null
}

async function loadTeamsOnRust(): Promise<
  CallResult<typeof Start.loadTeamsOnStart>
> {
  const items: CallResult<typeof Start.loadTeamsOnStart> = []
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
  data: CallData<typeof Start.loadTeamDirectoryOnStart>
}): Promise<CallResult<typeof Start.loadTeamDirectoryOnStart>> {
  return rustRequest("GET", "/api/workspace/team-directory", {
    query: { lifecycle: data },
  })
}

async function getTeamOnRust({
  data,
}: {
  data: CallData<typeof Start.getTeamOnStart>
}): Promise<CallResult<typeof Start.getTeamOnStart>> {
  return rustRequest("GET", teamPath(data.slug))
}

async function getTeamRouteStateOnRust({
  data,
}: {
  data: CallData<typeof Start.getTeamRouteStateOnStart>
}): Promise<CallResult<typeof Start.getTeamRouteStateOnStart>> {
  return rustRequest("GET", teamPath(data.slug, "/route-state"))
}

async function deleteTeamOnRust({
  data,
}: {
  data: CallData<typeof Start.deleteTeamOnStart>
}): Promise<CallResult<typeof Start.deleteTeamOnStart>> {
  return teamAccess(
    rustRequest<CallResult<typeof Start.deleteTeamOnStart>>(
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
  data: CallData<typeof Start.restoreTeamOnStart>
}): Promise<CallResult<typeof Start.restoreTeamOnStart>> {
  return teamAccess(
    rustRequest<CallResult<typeof Start.restoreTeamOnStart>>(
      "POST",
      teamPath(data.slug, "/restore")
    ),
    "restoring"
  )
}

async function leaveTeamOnRust({
  data,
}: {
  data: CallData<typeof Start.leaveTeamOnStart>
}): Promise<CallResult<typeof Start.leaveTeamOnStart>> {
  return teamAccess(
    rustRequest<CallResult<typeof Start.leaveTeamOnStart>>(
      "POST",
      teamPath(data.slug, "/leave")
    ),
    "leaving"
  )
}

async function updateTeamOnRust({
  data,
}: {
  data: CallData<typeof Start.updateTeamOnStart>
}): Promise<CallResult<typeof Start.updateTeamOnStart>> {
  return teamAccess(
    rustRequest<CallResult<typeof Start.updateTeamOnStart>>(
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
  data: CallData<typeof Start.joinTeamOnStart>
}): Promise<CallResult<typeof Start.joinTeamOnStart>> {
  return rustRequest("POST", teamPath(data.slug, "/join"))
}
