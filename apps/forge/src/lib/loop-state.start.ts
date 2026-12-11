import { z } from "zod"
import { createServerFn } from "@tanstack/react-start"
import { loopCommandSchema } from "./loop-contract"
import { provideStart } from "@/lib/server-transport/transport"
import { loadTeamLoops, persistTeamLoop } from "./loop-state"

export async function actor(data: z.infer<typeof binding>) {
  const [{ getRequest, setResponseHeader }, { requireSessionActor }] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
    ])
  setResponseHeader("Cache-Control", "private, no-store")
  const current = await requireSessionActor(getRequest())
  if (
    current.workspaceId !== data.workspaceId ||
    current.authentication.kind !== "session" ||
    current.authentication.sessionId !== data.sessionId
  )
    throw Error("The active session changed. Reload before continuing.")
  return current
}

export const binding = z.object({
  workspaceId: z.string().min(1),
  sessionId: z.string().min(1),
  teamId: z.uuid(),
})

export const loadTeamLoopsOnStart = createServerFn({ method: "GET" })
  .validator(binding)
  .handler(async ({ data }) => {
    const { readLoops } = await import("@/application/loops/loops.server")
    return JSON.stringify(await readLoops(await actor(data), data.teamId))
  })

export const persistTeamLoopOnStart = createServerFn({ method: "POST" })
  .validator(
    binding.extend({ commandKey: z.uuid(), command: loopCommandSchema })
  )
  .handler(async ({ data }) => {
    const { commandLoop } = await import("@/application/loops/loops.server")
    try {
      return JSON.stringify(
        await commandLoop(
          await actor(data),
          data.teamId,
          data.commandKey,
          data.command
        )
      )
    } catch (error) {
      if (
        error instanceof Error &&
        ["ApplicationAccessError", "ZodError", "LoopPolicyError"].includes(
          error.name
        )
      )
        return JSON.stringify({ status: "rejected", message: error.message })
      throw error
    }
  })

provideStart(loadTeamLoops, loadTeamLoopsOnStart)
provideStart(persistTeamLoop, persistTeamLoopOnStart)
