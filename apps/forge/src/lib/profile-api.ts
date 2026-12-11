import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./profile-api.start"
export const loadProfile =
  serverCall<typeof Start.loadProfileOnStart>(loadProfileOnRust)
export const saveProfile =
  serverCall<typeof Start.saveProfileOnStart>(saveProfileOnRust)

async function loadProfileOnRust(): Promise<
  CallResult<typeof Start.loadProfileOnStart>
> {
  return rustRequest("GET", "/api/account/profile")
}

async function saveProfileOnRust({
  data,
}: {
  data: CallData<typeof Start.saveProfileOnStart>
}): Promise<CallResult<typeof Start.saveProfileOnStart>> {
  return rustRequest("POST", "/api/account/profile", { body: data })
}
