import { z } from "zod"
import { createServerFn } from "@tanstack/react-start"
import { accountPreferenceCommandSchema } from "./account-preference-contract"
import type {
  PreferenceLoadResult,
  PreferenceSaveResult,
} from "./account-preference-contract"
import { ApplicationAccessError } from "@/application/authorization"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadStartedAssignmentAvailabilityOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const [
    { getRequest, setResponseHeader },
    { requireSessionActor },
    { startedAssignmentEnabled },
  ] = await Promise.all([
    import("@tanstack/react-start/server"),
    import("@/adapters/auth/session-actor.server"),
    import("@/application/issues/started-assignment.server"),
  ])
  setResponseHeader("Cache-Control", "private, no-store")
  await requireSessionActor(getRequest())
  return startedAssignmentEnabled()
})
export const loadStartedAssignmentAvailability = serverCall(
  loadStartedAssignmentAvailabilityOnStart,
  loadStartedAssignmentAvailabilityOnRust
)

const loadAccountPreferencesOnStart = createServerFn({ method: "GET" })
  .validator(
    z
      .object({ scope: z.enum(["account", "workspace"]).optional() })
      .strict()
      .optional()
  )
  .handler(async ({ data }): Promise<PreferenceLoadResult> => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/preferences/preferences.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    const actor = await requireSessionActor(getRequest())
    if (process.env.FORGE_PERSONAL_PREFERENCE_SYNC_ENABLED !== "true")
      return { status: "disabled" }
    return {
      status: "ready",
      snapshot: await service.readAccountPreferences(
        actor,
        data?.scope ?? "account"
      ),
    }
  })
export const loadAccountPreferences = serverCall(
  loadAccountPreferencesOnStart,
  loadAccountPreferencesOnRust
)
const saveAccountPreferencesOnStart = createServerFn({ method: "POST" })
  .validator(accountPreferenceCommandSchema)
  .handler(async ({ data }): Promise<PreferenceSaveResult> => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/preferences/preferences.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    const actor = await requireSessionActor(getRequest())
    const gatedFields = Object.keys(data.patch).filter((key) =>
      key.startsWith("agent.")
    )
    if (gatedFields.length) {
      const { featureSnapshot } =
        await import("@/application/features/features.server")
      if (featureSnapshot(actor).agentGuidance !== "enabled") {
        service.assertPreferenceSession(actor, data.sessionId)
        if (
          data.expectedWorkspaceId &&
          data.expectedWorkspaceId !== actor.workspaceId
        )
          throw new ApplicationAccessError()
        return {
          status: "unavailable",
          fields: gatedFields,
          snapshot: await service.readAccountPreferences(
            actor,
            data.scope ?? "account"
          ),
        }
      }
    }
    return service.patchAccountPreferences(actor, data)
  })
export const saveAccountPreferences = serverCall(
  saveAccountPreferencesOnStart,
  saveAccountPreferencesOnRust
)

async function loadStartedAssignmentAvailabilityOnRust(): Promise<
  CallResult<typeof loadStartedAssignmentAvailabilityOnStart>
> {
  return rustRequest("GET", "/api/workspace/preferences/started-assignment")
}

async function loadAccountPreferencesOnRust(options?: {
  data?: CallData<typeof loadAccountPreferencesOnStart>
}): Promise<CallResult<typeof loadAccountPreferencesOnStart>> {
  return rustRequest("GET", "/api/workspace/preferences", {
    query: { scope: options?.data?.scope },
  })
}

async function saveAccountPreferencesOnRust({
  data,
}: {
  data: CallData<typeof saveAccountPreferencesOnStart>
}): Promise<CallResult<typeof saveAccountPreferencesOnStart>> {
  return rustRequest("POST", "/api/workspace/preferences", { body: data })
}
