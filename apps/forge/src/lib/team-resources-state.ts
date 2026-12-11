import { createServerFn } from "@tanstack/react-start"
import { z } from "zod"
import { teamResourceCommandSchema } from "./team-resources-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const binding = z.object({
  workspaceId: z.string().min(1),
  sessionId: z.string().min(1),
})
async function context(data: z.infer<typeof binding>) {
  const [{ getRequest, setResponseHeader }, { requireSessionActor }] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
    ])
  setResponseHeader("Cache-Control", "private, no-store")
  const actor = await requireSessionActor(getRequest())
  if (
    actor.workspaceId !== data.workspaceId ||
    actor.authentication.kind !== "session" ||
    actor.authentication.sessionId !== data.sessionId
  )
    throw new Error("The active session changed. Reload before continuing.")
  return actor
}
const loadTeamResourcesOnStart = createServerFn({ method: "GET" })
  .validator(binding.extend({ teamId: z.uuid() }))
  .handler(async ({ data }) => {
    const actor = await context(data)
    const { readTeamResources } =
      await import("@/application/resources/team-resources.server")
    return JSON.stringify(await readTeamResources(actor, data.teamId))
  })
export const loadTeamResources = serverCall(
  loadTeamResourcesOnStart,
  loadTeamResourcesOnRust
)
const persistTeamResourcesOnStart = createServerFn({ method: "POST" })
  .validator(
    binding.extend({ commandKey: z.uuid(), command: teamResourceCommandSchema })
  )
  .handler(async ({ data }) => {
    const actor = await context(data)
    const { commandTeamResources } =
      await import("@/application/resources/team-resources.server")
    return JSON.stringify(
      await commandTeamResources(actor, data.commandKey, data.command)
    )
  })
export const persistTeamResources = serverCall(
  persistTeamResourcesOnStart,
  persistTeamResourcesOnRust
)

async function loadTeamResourcesOnRust({
  data,
}: {
  data: CallData<typeof loadTeamResourcesOnStart>
}): Promise<CallResult<typeof loadTeamResourcesOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/team-resources/read", {
      body: data,
    })
  )
}

async function persistTeamResourcesOnRust({
  data,
}: {
  data: CallData<typeof persistTeamResourcesOnStart>
}): Promise<CallResult<typeof persistTeamResourcesOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/team-resources", { body: data })
  )
}
