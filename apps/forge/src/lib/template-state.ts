import {
  serverCall,
  rustCommand,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./template-state.start"
export const loadTemplates =
  serverCall<typeof Start.loadTemplatesOnStart>(loadTemplatesOnRust)
export const saveTemplate =
  serverCall<typeof Start.saveTemplateOnStart>(saveTemplateOnRust)
export const deleteTemplate =
  serverCall<typeof Start.deleteTemplateOnStart>(deleteTemplateOnRust)
export const setDefaultTemplate = serverCall<
  typeof Start.setDefaultTemplateOnStart
>(setDefaultTemplateOnRust)

async function loadTemplatesOnRust({
  data,
}: {
  data: CallData<typeof Start.loadTemplatesOnStart>
}): Promise<CallResult<typeof Start.loadTemplatesOnStart>> {
  return rustCommand("/api/workspace/templates/read", data)
}

async function saveTemplateOnRust({
  data,
}: {
  data: CallData<typeof Start.saveTemplateOnStart>
}): Promise<CallResult<typeof Start.saveTemplateOnStart>> {
  return rustCommand("/api/workspace/templates/save", data)
}

async function deleteTemplateOnRust({
  data,
}: {
  data: CallData<typeof Start.deleteTemplateOnStart>
}): Promise<CallResult<typeof Start.deleteTemplateOnStart>> {
  return rustCommand("/api/workspace/templates/delete", data)
}

async function setDefaultTemplateOnRust({
  data,
}: {
  data: CallData<typeof Start.setDefaultTemplateOnStart>
}): Promise<CallResult<typeof Start.setDefaultTemplateOnStart>> {
  return rustCommand("/api/workspace/templates/default", data)
}
