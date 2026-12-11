import { z } from "zod"
import { createServerFn } from "@tanstack/react-start"
import { browserIssueQuerySchema } from "./issue-query-contract"
import { browserEditIssueSchema } from "./canonical-issue-edit-contract"
import { initiativeProjectSchema } from "./initiatives"
import { browserCreateIssueSchema } from "./canonical-issue-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadCanonicalIssuesOnStart = createServerFn({ method: "GET" }).handler(
  async () => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/issues/issues.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    return JSON.stringify(
      await service.readCanonicalIssues(
        await requireSessionActor(getRequest()),
        true
      )
    )
  }
)
export const loadCanonicalIssues = serverCall(
  loadCanonicalIssuesOnStart,
  loadCanonicalIssuesOnRust
)
const persistCanonicalIssueOnStart = createServerFn({ method: "POST" })
  .validator(browserCreateIssueSchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/issues/issues.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    const actor = await requireSessionActor(getRequest())
    if (
      actor.workspaceId !== data.workspaceId ||
      actor.authentication.kind !== "session" ||
      actor.authentication.sessionId !== data.sessionId
    )
      throw new Error(
        "The active session changed. Reload before creating this issue."
      )
    const { workspaceId: _workspaceId, sessionId: _sessionId, ...input } = data
    return JSON.stringify(await service.createCanonicalIssue(actor, input))
  })
export const persistCanonicalIssue = serverCall(
  persistCanonicalIssueOnStart,
  persistCanonicalIssueOnRust
)

export const importCanonicalProjectState = createServerFn({ method: "POST" })
  .validator(
    z
      .object({
        workspaceId: z.string().min(1),
        sessionId: z.string().min(1),
        commandKey: z.string().min(1).max(255),
        project: initiativeProjectSchema,
      })
      .strict()
  )
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/issues/issues.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    const actor = await requireSessionActor(getRequest())
    if (
      actor.workspaceId !== data.workspaceId ||
      actor.authentication.kind !== "session" ||
      actor.authentication.sessionId !== data.sessionId
    )
      throw new Error("The active session changed.")
    return service.importCanonicalProject(actor, {
      commandKey: data.commandKey,
      project: data.project,
    })
  })

const persistCanonicalIssueEditsOnStart = createServerFn({ method: "POST" })
  .validator(browserEditIssueSchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/issues/edit-issues.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    const actor = await requireSessionActor(getRequest())
    if (
      actor.workspaceId !== data.workspaceId ||
      actor.authentication.kind !== "session" ||
      actor.authentication.sessionId !== data.sessionId
    )
      throw new Error("The active session changed.")
    const { workspaceId: _workspaceId, sessionId: _sessionId, ...input } = data
    return JSON.stringify(await service.editCanonicalIssues(actor, input))
  })
export const persistCanonicalIssueEdits = serverCall(
  persistCanonicalIssueEditsOnStart,
  persistCanonicalIssueEditsOnRust
)

const loadIssueQueryOnStart = createServerFn({ method: "GET" })
  .validator(browserIssueQuerySchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      { queryCanonicalIssues },
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/issues/query-issues.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    const actor = await requireSessionActor(getRequest())
    if (
      actor.workspaceId !== data.workspaceId ||
      actor.authentication.kind !== "session" ||
      actor.authentication.sessionId !== data.sessionId
    )
      throw new Error("The active session changed. Reload the issue list.")
    return JSON.stringify(await queryCanonicalIssues(actor, data.query))
  })
export const loadIssueQuery = serverCall(
  loadIssueQueryOnStart,
  loadIssueQueryOnRust
)

const loadIssueDetailOnStart = createServerFn({ method: "GET" })
  .validator(
    z
      .object({
        workspaceId: z.string().min(1),
        sessionId: z.string().min(1),
        id: z.uuid(),
      })
      .strict()
  )
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      { db },
      { currentCommandActor },
      { readIssueRows },
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/db"),
      import("@/application/commands/command-actor.server"),
      import("@/application/issues/issues.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    const actor = await requireSessionActor(getRequest())
    if (
      actor.workspaceId !== data.workspaceId ||
      actor.authentication.kind !== "session" ||
      actor.authentication.sessionId !== data.sessionId
    )
      throw new Error("The active session changed.")
    return JSON.stringify(
      await db.transaction(async (tx) =>
        readIssueRows(tx, await currentCommandActor(tx, actor), [data.id])
      )
    )
  })
export const loadIssueDetail = serverCall(
  loadIssueDetailOnStart,
  loadIssueDetailOnRust
)

async function loadCanonicalIssuesOnRust(): Promise<
  CallResult<typeof loadCanonicalIssuesOnStart>
> {
  return JSON.stringify(
    await rustRequest("GET", "/api/workspace/issues", {
      query: { metadataOnly: true },
    })
  )
}

async function persistCanonicalIssueOnRust({
  data,
}: {
  data: CallData<typeof persistCanonicalIssueOnStart>
}): Promise<CallResult<typeof persistCanonicalIssueOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues", { body: data })
  )
}

async function persistCanonicalIssueEditsOnRust({
  data,
}: {
  data: CallData<typeof persistCanonicalIssueEditsOnStart>
}): Promise<CallResult<typeof persistCanonicalIssueEditsOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/edit", { body: data })
  )
}

async function loadIssueQueryOnRust({
  data,
}: {
  data: CallData<typeof loadIssueQueryOnStart>
}): Promise<CallResult<typeof loadIssueQueryOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/query", { body: data })
  )
}

async function loadIssueDetailOnRust({
  data,
}: {
  data: CallData<typeof loadIssueDetailOnStart>
}): Promise<CallResult<typeof loadIssueDetailOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/detail", { body: data })
  )
}
