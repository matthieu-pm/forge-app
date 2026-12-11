import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./preference-import-state.start"
export const loadPreferenceImports = serverCall<
  typeof Start.loadPreferenceImportsOnStart
>(loadPreferenceImportsOnRust)
export const preparePreferenceImport = serverCall<
  typeof Start.preparePreferenceImportOnStart
>(preparePreferenceImportOnRust)
export const applyPreferenceImportField = serverCall<
  typeof Start.applyPreferenceImportFieldOnStart
>(applyPreferenceImportFieldOnRust)

async function loadPreferenceImportsOnRust({
  data,
}: {
  data: CallData<typeof Start.loadPreferenceImportsOnStart>
}): Promise<CallResult<typeof Start.loadPreferenceImportsOnStart>> {
  return rustRequest("POST", "/api/workspace/preference-imports", {
    body: data,
  })
}

async function preparePreferenceImportOnRust({
  data,
}: {
  data: CallData<typeof Start.preparePreferenceImportOnStart>
}): Promise<CallResult<typeof Start.preparePreferenceImportOnStart>> {
  return rustRequest("POST", "/api/workspace/preference-imports/prepare", {
    body: data,
  })
}

async function applyPreferenceImportFieldOnRust({
  data,
}: {
  data: CallData<typeof Start.applyPreferenceImportFieldOnStart>
}): Promise<CallResult<typeof Start.applyPreferenceImportFieldOnStart>> {
  return rustRequest("POST", "/api/workspace/preference-imports/apply", {
    body: data,
  })
}
