import { createServerFn, createServerOnlyFn } from "@tanstack/react-start"
import {
  defaultTemplateSchema,
  deleteTemplateSchema,
  saveTemplateSchema,
  templateScopeSchema,
} from "@/lib/template-contract"
import { provideStart } from "@/lib/server-transport/transport"
import {
  loadTemplates,
  saveTemplate,
  deleteTemplate,
  setDefaultTemplate,
} from "./template-state"

export const dependencies = createServerOnlyFn(async () => {
  const [{ getRequest }, { requireSessionActor }, application] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/templates/templates.server"),
    ])
  return { actor: await requireSessionActor(getRequest()), application }
})

export const loadTemplatesOnStart = createServerFn({ method: "GET" })
  .validator(templateScopeSchema)
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    return application.loadDirectory(actor, data.slug)
  })

export const saveTemplateOnStart = createServerFn({ method: "POST" })
  .validator(saveTemplateSchema)
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    return application.saveTemplate(actor, data)
  })

export const deleteTemplateOnStart = createServerFn({ method: "POST" })
  .validator(deleteTemplateSchema)
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    return application.deleteTemplate(actor, data)
  })

export const setDefaultTemplateOnStart = createServerFn({ method: "POST" })
  .validator(defaultTemplateSchema)
  .handler(async ({ data }) => {
    const { actor, application } = await dependencies()
    return application.setDefault(actor, data)
  })

provideStart(loadTemplates, loadTemplatesOnStart)
provideStart(saveTemplate, saveTemplateOnStart)
provideStart(deleteTemplate, deleteTemplateOnStart)
provideStart(setDefaultTemplate, setDefaultTemplateOnStart)
