import {
  serverCall,
  inBand,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./api-key-state.start"
export const createWorkspaceApiKey = serverCall<
  typeof Start.createWorkspaceApiKeyOnStart
>(createWorkspaceApiKeyOnRust)
export const listWorkspaceApiKeys = serverCall<
  typeof Start.listWorkspaceApiKeysOnStart
>(listWorkspaceApiKeysOnRust)
export const loadWorkspaceApiKeyPolicy = serverCall<
  typeof Start.loadWorkspaceApiKeyPolicyOnStart
>(loadWorkspaceApiKeyPolicyOnRust)
export const revokeWorkspaceApiKey = serverCall<
  typeof Start.revokeWorkspaceApiKeyOnStart
>(revokeWorkspaceApiKeyOnRust)

async function createWorkspaceApiKeyOnRust({
  data,
}: {
  data: CallData<typeof Start.createWorkspaceApiKeyOnStart>
}): Promise<CallResult<typeof Start.createWorkspaceApiKeyOnStart>> {
  return rustRequest("POST", "/api/workspace/api-keys", { body: data })
}

async function listWorkspaceApiKeysOnRust(): Promise<
  CallResult<typeof Start.listWorkspaceApiKeysOnStart>
> {
  return rustRequest("GET", "/api/workspace/api-keys")
}

async function loadWorkspaceApiKeyPolicyOnRust(): Promise<
  CallResult<typeof Start.loadWorkspaceApiKeyPolicyOnStart>
> {
  return rustRequest("GET", "/api/workspace/api-keys/policy")
}

async function revokeWorkspaceApiKeyOnRust({
  data,
}: {
  data: CallData<typeof Start.revokeWorkspaceApiKeyOnStart>
}): Promise<CallResult<typeof Start.revokeWorkspaceApiKeyOnStart>> {
  return inBand(
    rustRequest<{ ok: true }>("POST", "/api/workspace/api-keys/revoke", {
      body: { keyId: data.keyId },
    }),
    (error) => {
      if (error.status !== 404) throw error
      return { ok: false as const, code: "NOT_FOUND" as const }
    }
  )
}
