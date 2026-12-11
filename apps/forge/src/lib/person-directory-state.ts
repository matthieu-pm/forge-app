import { createServerFn } from "@tanstack/react-start"
import { z } from "zod"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadPersonDirectoryOnStart = createServerFn({ method: "GET" })
  .validator(
    z.object({ workspaceId: z.string(), sessionId: z.string() }).strict()
  )
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/preferences/person-directory.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    return service.readPersonDirectory(
      await requireSessionActor(getRequest()),
      data
    )
  })
export const loadPersonDirectory = serverCall(
  loadPersonDirectoryOnStart,
  loadPersonDirectoryOnRust
)

async function loadPersonDirectoryOnRust({
  data,
}: {
  data: CallData<typeof loadPersonDirectoryOnStart>
}): Promise<CallResult<typeof loadPersonDirectoryOnStart>> {
  return rustRequest("POST", "/api/workspace/people", {
    body: { workspaceId: data.workspaceId, sessionId: data.sessionId },
  })
}
