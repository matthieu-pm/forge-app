import { createServerFn } from "@tanstack/react-start"
import {
  browserChangeRelationshipSchema,
  browserRelationshipQuerySchema,
  browserRelationshipSearchSchema,
} from "./issue-relationship-contract"
import { provideStart } from "@/lib/server-transport/transport"
import {
  loadIssueRelationships,
  persistIssueRelationship,
  searchIssueRelationships,
} from "./issue-relationship-state"

export async function relationshipActor(identity: {
  workspaceId: string
  sessionId: string
}) {
  const [{ getRequest, setResponseHeader }, { requireSessionActor }] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
    ])
  setResponseHeader("Cache-Control", "private, no-store")
  const actor = await requireSessionActor(getRequest())
  if (
    actor.workspaceId !== identity.workspaceId ||
    actor.authentication.kind !== "session" ||
    actor.authentication.sessionId !== identity.sessionId
  )
    throw new Error(
      "The active session changed. Reload before editing relationships."
    )
  return actor
}

export const loadIssueRelationshipsOnStart = createServerFn({ method: "GET" })
  .validator(browserRelationshipQuerySchema)
  .handler(async ({ data }) => {
    const actor = await relationshipActor(data)
    const { readIssueRelationships } =
      await import("@/application/issues/issue-relationships.server")
    const { workspaceId: _w, sessionId: _s, ...input } = data
    return JSON.stringify(await readIssueRelationships(actor, input))
  })

export const persistIssueRelationshipOnStart = createServerFn({
  method: "POST",
})
  .validator(browserChangeRelationshipSchema)
  .handler(async ({ data }) => {
    const actor = await relationshipActor(data)
    const { changeIssueRelationship } =
      await import("@/application/issues/issue-relationships.server")
    const { workspaceId: _w, sessionId: _s, ...input } = data
    return JSON.stringify(await changeIssueRelationship(actor, input))
  })

export const searchIssueRelationshipsOnStart = createServerFn({ method: "GET" })
  .validator(browserRelationshipSearchSchema)
  .handler(async ({ data }) => {
    const actor = await relationshipActor(data)
    const { searchRelationshipIssues } =
      await import("@/application/issues/issue-relationships.server")
    const { workspaceId: _w, sessionId: _s, ...input } = data
    return JSON.stringify(await searchRelationshipIssues(actor, input))
  })

provideStart(loadIssueRelationships, loadIssueRelationshipsOnStart)
provideStart(persistIssueRelationship, persistIssueRelationshipOnStart)
provideStart(searchIssueRelationships, searchIssueRelationshipsOnStart)
