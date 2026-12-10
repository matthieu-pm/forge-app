import { createServerFn, createServerOnlyFn } from "@tanstack/react-start"
import {
  browserApplyTemplateSchema,
  templateApplicationQuerySchema,
} from "./template-application-contract"
import {
  serverCall,
  rustCommand,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const applicationDependencies = createServerOnlyFn(async () => {
  const [
    { getRequest, setResponseHeader },
    { requireSessionActor },
    application,
  ] = await Promise.all([
    import("@tanstack/react-start/server"),
    import("@/adapters/auth/session-actor.server"),
    import("@/application/templates/template-application.server"),
  ])
  setResponseHeader("Cache-Control", "private, no-store")
  return { actor: await requireSessionActor(getRequest()), application }
})
const loadTemplateApplicationsOnStart = createServerFn({ method: "GET" })
  .validator(templateApplicationQuerySchema)
  .handler(async ({ data }) => {
    const { actor, application } = await applicationDependencies()
    return application.loadApplicationDirectory(actor, data)
  })
export const loadTemplateApplications = serverCall(
  loadTemplateApplicationsOnStart,
  loadTemplateApplicationsOnRust
)
const loadTemplateReferencesOnStart = createServerFn({ method: "GET" }).handler(
  async () => {
    const { actor, application } = await applicationDependencies()
    return application.loadTemplateReferences(actor)
  }
)
export const loadTemplateReferences = serverCall(
  loadTemplateReferencesOnStart,
  loadTemplateReferencesOnRust
)
const instantiateTemplateOnStart = createServerFn({ method: "POST" })
  .validator(browserApplyTemplateSchema)
  .handler(async ({ data }) => {
    const { actor, application } = await applicationDependencies()
    if (
      actor.workspaceId !== data.workspaceId ||
      actor.authentication.kind !== "session" ||
      actor.authentication.sessionId !== data.sessionId
    )
      throw new Error(
        "The active session changed. Reload before creating from a template."
      )
    const { workspaceId: _workspaceId, sessionId: _sessionId, ...input } = data
    return application.applyTemplate(actor, input)
  })
export const instantiateTemplate = serverCall(
  instantiateTemplateOnStart,
  instantiateTemplateOnRust
)

async function loadTemplateApplicationsOnRust({
  data,
}: {
  data: CallData<typeof loadTemplateApplicationsOnStart>
}): Promise<CallResult<typeof loadTemplateApplicationsOnStart>> {
  return rustCommand("/api/workspace/templates/applications", data)
}

async function loadTemplateReferencesOnRust(): Promise<
  CallResult<typeof loadTemplateReferencesOnStart>
> {
  return rustCommand("/api/workspace/templates/references")
}

async function instantiateTemplateOnRust({
  data,
}: {
  data: CallData<typeof instantiateTemplateOnStart>
}): Promise<CallResult<typeof instantiateTemplateOnStart>> {
  return rustRequest("POST", "/api/workspace/templates/apply", { body: data })
}
