import { createServerFn } from "@tanstack/react-start"
import {
  preferenceImportIdentitySchema,
  preferenceImportPlanSchema,
  preferenceImportRequestSchema,
} from "./preference-import-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

async function boundary() {
  const [{ getRequest, setResponseHeader }, { requireSessionActor }, service] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/preferences/preference-import.server"),
    ])
  setResponseHeader("Cache-Control", "private, no-store")
  return { actor: await requireSessionActor(getRequest()), service }
}
const loadPreferenceImportsOnStart = createServerFn({ method: "GET" })
  .validator(preferenceImportIdentitySchema)
  .handler(async ({ data }) => {
    const { actor, service } = await boundary()
    return service.loadPreferenceImports(actor, data)
  })
export const loadPreferenceImports = serverCall(
  loadPreferenceImportsOnStart,
  loadPreferenceImportsOnRust
)
const preparePreferenceImportOnStart = createServerFn({ method: "POST" })
  .validator(preferenceImportPlanSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await boundary()
    return service.preparePreferenceImport(actor, data)
  })
export const preparePreferenceImport = serverCall(
  preparePreferenceImportOnStart,
  preparePreferenceImportOnRust
)
const applyPreferenceImportFieldOnStart = createServerFn({ method: "POST" })
  .validator(preferenceImportRequestSchema)
  .handler(async ({ data }) => {
    const { actor, service } = await boundary()
    return service.applyPreferenceImportField(actor, data)
  })
export const applyPreferenceImportField = serverCall(
  applyPreferenceImportFieldOnStart,
  applyPreferenceImportFieldOnRust
)

async function loadPreferenceImportsOnRust({
  data,
}: {
  data: CallData<typeof loadPreferenceImportsOnStart>
}): Promise<CallResult<typeof loadPreferenceImportsOnStart>> {
  return rustRequest("POST", "/api/workspace/preference-imports", {
    body: data,
  })
}

async function preparePreferenceImportOnRust({
  data,
}: {
  data: CallData<typeof preparePreferenceImportOnStart>
}): Promise<CallResult<typeof preparePreferenceImportOnStart>> {
  return rustRequest("POST", "/api/workspace/preference-imports/prepare", {
    body: data,
  })
}

async function applyPreferenceImportFieldOnRust({
  data,
}: {
  data: CallData<typeof applyPreferenceImportFieldOnStart>
}): Promise<CallResult<typeof applyPreferenceImportFieldOnStart>> {
  return rustRequest("POST", "/api/workspace/preference-imports/apply", {
    body: data,
  })
}
