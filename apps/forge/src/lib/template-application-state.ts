import {
  serverCall,
  rustCommand,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./template-application-state.start"
export const loadTemplateApplications = serverCall<
  typeof Start.loadTemplateApplicationsOnStart
>(loadTemplateApplicationsOnRust)
export const loadTemplateReferences = serverCall<
  typeof Start.loadTemplateReferencesOnStart
>(loadTemplateReferencesOnRust)
export const instantiateTemplate = serverCall<
  typeof Start.instantiateTemplateOnStart
>(instantiateTemplateOnRust)

async function loadTemplateApplicationsOnRust({
  data,
}: {
  data: CallData<typeof Start.loadTemplateApplicationsOnStart>
}): Promise<CallResult<typeof Start.loadTemplateApplicationsOnStart>> {
  return rustCommand("/api/workspace/templates/applications", data)
}

async function loadTemplateReferencesOnRust(): Promise<
  CallResult<typeof Start.loadTemplateReferencesOnStart>
> {
  return rustCommand("/api/workspace/templates/references")
}

async function instantiateTemplateOnRust({
  data,
}: {
  data: CallData<typeof Start.instantiateTemplateOnStart>
}): Promise<CallResult<typeof Start.instantiateTemplateOnStart>> {
  return rustRequest("POST", "/api/workspace/templates/apply", { body: data })
}
