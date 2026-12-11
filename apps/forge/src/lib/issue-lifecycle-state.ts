import { createServerFn } from "@tanstack/react-start"
import {
  browserInactiveIssuesSchema,
  browserIssueLifecycleSchema,
} from "./issue-lifecycle-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

async function lifecycleActor(identity: {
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
    throw new Error("The active session changed. Reload to try again.")
  return actor
}
const persistIssueLifecycleOnStart = createServerFn({ method: "POST" })
  .validator(browserIssueLifecycleSchema)
  .handler(async ({ data }) => {
    const actor = await lifecycleActor(data)
    const { changeIssueLifecycle } =
      await import("@/application/issues/issue-lifecycle.server")
    const { workspaceId: _w, sessionId: _s, ...input } = data
    return JSON.stringify(await changeIssueLifecycle(actor, input))
  })
export const persistIssueLifecycle = serverCall(
  persistIssueLifecycleOnStart,
  persistIssueLifecycleOnRust
)
const loadInactiveIssuesOnStart = createServerFn({ method: "GET" })
  .validator(browserInactiveIssuesSchema)
  .handler(async ({ data }) => {
    const actor = await lifecycleActor(data)
    const { listInactiveIssues } =
      await import("@/application/issues/issue-lifecycle.server")
    const { workspaceId: _w, sessionId: _s, ...input } = data
    return JSON.stringify(await listInactiveIssues(actor, input))
  })
export const loadInactiveIssues = serverCall(
  loadInactiveIssuesOnStart,
  loadInactiveIssuesOnRust
)

async function persistIssueLifecycleOnRust({
  data,
}: {
  data: CallData<typeof persistIssueLifecycleOnStart>
}): Promise<CallResult<typeof persistIssueLifecycleOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/lifecycle", { body: data })
  )
}

async function loadInactiveIssuesOnRust({
  data,
}: {
  data: CallData<typeof loadInactiveIssuesOnStart>
}): Promise<CallResult<typeof loadInactiveIssuesOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/inactive", { body: data })
  )
}
