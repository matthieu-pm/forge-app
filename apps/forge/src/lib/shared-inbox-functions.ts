import {
  serverCall,
  rustCommand,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./shared-inbox-functions.start"
export const loadSharedInbox = serverCall<typeof Start.loadSharedInboxOnStart>(
  loadSharedInboxOnRust
)

async function loadSharedInboxOnRust({
  data,
}: {
  data: CallData<typeof Start.loadSharedInboxOnStart>
}): Promise<CallResult<typeof Start.loadSharedInboxOnStart>> {
  return rustCommand("/api/workspace/inbox", data)
}
