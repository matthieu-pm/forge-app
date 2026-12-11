import { createServerFn } from "@tanstack/react-start"
import { definitionCommandSchema } from "./issue-definition-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const loadIssueDefinitionsOnStart = createServerFn({ method: "GET" }).handler(
  async () => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/issue-definitions/definitions.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    return service.readAllIssueDefinitions(
      await requireSessionActor(getRequest())
    )
  }
)
export const loadIssueDefinitions = serverCall(
  loadIssueDefinitionsOnStart,
  loadIssueDefinitionsOnRust
)
const persistIssueDefinitionsOnStart = createServerFn({ method: "POST" })
  .validator(definitionCommandSchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/issue-definitions/definitions.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    return service.saveIssueDefinitions(
      await requireSessionActor(getRequest()),
      data
    )
  })
export const persistIssueDefinitions = serverCall(
  persistIssueDefinitionsOnStart,
  persistIssueDefinitionsOnRust
)

async function loadIssueDefinitionsOnRust(): Promise<
  CallResult<typeof loadIssueDefinitionsOnStart>
> {
  return rustRequest("GET", "/api/workspace/issue-definitions")
}

async function persistIssueDefinitionsOnRust({
  data,
}: {
  data: CallData<typeof persistIssueDefinitionsOnStart>
}): Promise<CallResult<typeof persistIssueDefinitionsOnStart>> {
  return rustRequest("POST", "/api/workspace/issue-definitions", {
    body: data,
  })
}
