import { createServerFn, createServerOnlyFn } from "@tanstack/react-start"
import {
  defaultTemplateSchema,
  deleteTemplateSchema,
  saveTemplateSchema,
  templateScopeSchema,
} from "@/lib/template-contract"
import {
  serverCall,
  rustCommand,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const dependencies = createServerOnlyFn(async () => {
  const [{ getRequest }, { requireSessionActor }, application] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/templates/templates.server"),
    ])
  return { actor: await requireSessionActor(getRequest()), application }
})
const loadTemplatesOnStart = createServerFn({ method: "GET" })
  .validator(templateScopeSchema)
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    return application.loadDirectory(actor, data.slug)
  })
export const loadTemplates = serverCall(
  loadTemplatesOnStart,
  loadTemplatesOnRust
)
const saveTemplateOnStart = createServerFn({ method: "POST" })
  .validator(saveTemplateSchema)
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    return application.saveTemplate(actor, data)
  })
export const saveTemplate = serverCall(saveTemplateOnStart, saveTemplateOnRust)
const deleteTemplateOnStart = createServerFn({ method: "POST" })
  .validator(deleteTemplateSchema)
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    return application.deleteTemplate(actor, data)
  })
export const deleteTemplate = serverCall(
  deleteTemplateOnStart,
  deleteTemplateOnRust
)
const setDefaultTemplateOnStart = createServerFn({ method: "POST" })
  .validator(defaultTemplateSchema)
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    return application.setDefault(actor, data)
  })
export const setDefaultTemplate = serverCall(
  setDefaultTemplateOnStart,
  setDefaultTemplateOnRust
)

async function loadTemplatesOnRust({
  data,
}: {
  data: CallData<typeof loadTemplatesOnStart>
}): Promise<CallResult<typeof loadTemplatesOnStart>> {
  return rustCommand("/api/workspace/templates/read", data)
}

async function saveTemplateOnRust({
  data,
}: {
  data: CallData<typeof saveTemplateOnStart>
}): Promise<CallResult<typeof saveTemplateOnStart>> {
  return rustCommand("/api/workspace/templates/save", data)
}

async function deleteTemplateOnRust({
  data,
}: {
  data: CallData<typeof deleteTemplateOnStart>
}): Promise<CallResult<typeof deleteTemplateOnStart>> {
  return rustCommand("/api/workspace/templates/delete", data)
}

async function setDefaultTemplateOnRust({
  data,
}: {
  data: CallData<typeof setDefaultTemplateOnStart>
}): Promise<CallResult<typeof setDefaultTemplateOnStart>> {
  return rustCommand("/api/workspace/templates/default", data)
}
