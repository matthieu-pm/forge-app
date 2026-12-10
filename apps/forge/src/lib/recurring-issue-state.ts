import { createServerFn, createServerOnlyFn } from "@tanstack/react-start"
import { z } from "zod"
import { deleteTemplateSchema, templateQuerySchema } from "./template-contract"
import { saveRecurringIssueSchema } from "./recurring-issue-contract"
import {
  serverCall,
  rustCommand,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const dependencies = createServerOnlyFn(async () => {
  const [
    { getRequest, setResponseHeader },
    { requireSessionActor },
    application,
  ] = await Promise.all([
    import("@tanstack/react-start/server"),
    import("@/adapters/auth/session-actor.server"),
    import("@/application/recurring-issues/recurring-issues.server"),
  ])
  setResponseHeader("Cache-Control", "private, no-store")
  const actor = await requireSessionActor(getRequest())
  const { requireFeatureWrite } =
    await import("@/application/features/features.server")
  requireFeatureWrite(actor, "recurringIssues")
  return { actor, application }
})
const loadRecurringIssuesOnStart = createServerFn({ method: "GET" })
  .validator(templateQuerySchema)
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    return application.loadRecurringIssues(actor, data.slug)
  })
export const loadRecurringIssues = serverCall(
  loadRecurringIssuesOnStart,
  loadRecurringIssuesOnRust
)
const saveRecurringIssueOnStart = createServerFn({ method: "POST" })
  .validator(
    saveRecurringIssueSchema.extend({
      workspaceId: z.string().min(1),
      sessionId: z.string().min(1),
    })
  )
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    if (
      actor.workspaceId !== data.workspaceId ||
      actor.authentication.kind !== "session" ||
      actor.authentication.sessionId !== data.sessionId
    )
      throw new Error(
        "The active session changed. Reload before saving the recurring issue."
      )
    const { workspaceId: _workspaceId, sessionId: _sessionId, ...input } = data
    try {
      return {
        ok: true as const,
        ...(await application.saveRecurringIssue(actor, input)),
      }
    } catch (error) {
      const { TemplateValidationError } =
        await import("@/application/templates/template-forms")
      if (error instanceof TemplateValidationError)
        return { ok: false as const, message: error.message }
      throw error
    }
  })
export const saveRecurringIssue = serverCall(
  saveRecurringIssueOnStart,
  saveRecurringIssueOnRust
)
const deleteRecurringIssueOnStart = createServerFn({ method: "POST" })
  .validator(
    deleteTemplateSchema.extend({
      slug: z.string().min(1),
      updatedAt: z.string().datetime(),
    })
  )
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    return application.deleteRecurringIssue(actor, data)
  })
export const deleteRecurringIssue = serverCall(
  deleteRecurringIssueOnStart,
  deleteRecurringIssueOnRust
)

async function loadRecurringIssuesOnRust({
  data,
}: {
  data: CallData<typeof loadRecurringIssuesOnStart>
}): Promise<CallResult<typeof loadRecurringIssuesOnStart>> {
  return rustCommand("/api/workspace/recurring-issues/read", data)
}

async function saveRecurringIssueOnRust({
  data,
}: {
  data: CallData<typeof saveRecurringIssueOnStart>
}): Promise<CallResult<typeof saveRecurringIssueOnStart>> {
  return rustRequest("POST", "/api/workspace/recurring-issues/save", {
    body: data,
  })
}

async function deleteRecurringIssueOnRust({
  data,
}: {
  data: CallData<typeof deleteRecurringIssueOnStart>
}): Promise<CallResult<typeof deleteRecurringIssueOnStart>> {
  return rustCommand("/api/workspace/recurring-issues/delete", data)
}
