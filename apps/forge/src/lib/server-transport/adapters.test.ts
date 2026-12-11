import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { getAuthState } from "@/lib/auth-state"
import { loadCanonicalIssues } from "@/lib/canonical-issue-state"
import { loadCalls, syncMeetingCalls } from "@/lib/calls-state"
import { persistTeamLoop } from "@/lib/loop-state"
import { manageWorkspaceAccess } from "@/lib/member-state"
import { retireProtectedSession } from "@/lib/protected-session"
import { addTeamMembers } from "@/lib/team-member-state"
import { createTeam, getTeamRouteState, loadTeams } from "@/lib/team-state"
import { loadViewProjects } from "@/lib/saved-view-functions"
import { loadSharedInbox } from "@/lib/shared-inbox-functions"

vi.mock("@tanstack/react-start", () => {
  const builder = {
    validator: () => builder,
    handler: () => () => {
      throw new Error("The Start transport must not run.")
    },
  }
  return {
    createServerFn: () => builder,
    createServerOnlyFn: (fn: unknown) => fn,
  }
})

const fetchMock = vi.fn<typeof fetch>()
type Route = { method: string; url: string; body?: unknown }
const routes = new Map<string, () => Response>()

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), { status })
}
function reply(method: string, url: string, response: () => Response) {
  routes.set(`${method} ${url}`, response)
}
function sent(): Array<Route> {
  return fetchMock.mock.calls.map(([input, init]) => ({
    method: init?.method ?? "GET",
    url: String(input),
    ...(init?.body ? { body: JSON.parse(String(init.body)) } : {}),
  }))
}

beforeEach(() => {
  retireProtectedSession()
  vi.stubEnv("VITE_FORGE_SERVER_TRANSPORT", "rust")
  vi.stubGlobal("fetch", fetchMock)
  reply("GET", "/api/workspace/features", () =>
    json({ workspaceId: "w", sessionId: "s", userId: "u", features: {} })
  )
  fetchMock.mockImplementation(async (input, init) => {
    const response = routes.get(`${init?.method ?? "GET"} ${String(input)}`)
    if (!response) throw new Error(`Unexpected ${String(input)}`)
    return response()
  })
})
afterEach(() => {
  routes.clear()
  fetchMock.mockReset()
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
})

describe("Rust adapters", () => {
  it("reads the auth bootstrap from Rust", async () => {
    const state = { user: null, session: null, workspace: null }
    reply("GET", "/api/workspace/auth-state", () => json(state))

    await expect(getAuthState()).resolves.toEqual(state)
  })

  it("normalizes and encodes team slugs like the server validator", async () => {
    reply("GET", "/api/workspace/teams/core/route-state", () =>
      json({ status: "not-found" })
    )

    await expect(
      getTeamRouteState({ data: { slug: " CORE " } })
    ).resolves.toEqual({ status: "not-found" })
  })

  it("follows team pages until the cursor runs out", async () => {
    reply("GET", "/api/workspace/teams", () =>
      json({ items: [{ slug: "a" }], nextCursor: "next" })
    )
    reply("GET", "/api/workspace/teams?cursor=next", () =>
      json({ items: [{ slug: "b" }], nextCursor: null })
    )

    await expect(loadTeams()).resolves.toEqual([{ slug: "a" }, { slug: "b" }])
  })

  it("returns the team access result when the session is refused", async () => {
    reply("POST", "/api/workspace/teams", () =>
      json(
        { code: "UNAUTHORIZED", message: "Authenticated session required." },
        401
      )
    )

    await expect(
      createTeam({
        data: { name: "Core", identifier: "CORE" } as never,
      })
    ).resolves.toEqual({
      ok: false,
      code: "UNAUTHENTICATED",
      message: "Sign in before creating a team.",
    })
  })

  it("keeps the add-members refusal message for invalid member ids", async () => {
    reply("POST", "/api/workspace/teams/core/members", () =>
      json(
        { code: "INVALID_BODY", message: "The request body is invalid." },
        400
      )
    )

    await expect(
      addTeamMembers({ data: { slug: "core", userIds: ["x"] } })
    ).resolves.toEqual({
      ok: false,
      message: "Choose existing members of this workspace.",
    })
  })

  it("re-serializes reads that the server function returned as JSON text", async () => {
    reply("GET", "/api/workspace/issues?metadataOnly=true", () =>
      json({ issues: [] })
    )
    reply("POST", "/api/workspace/views/projects", () =>
      json({ projects: [{ id: "p" }], authority: {} })
    )

    await expect(loadCanonicalIssues()).resolves.toBe('{"issues":[]}')
    await expect(
      loadViewProjects({
        data: { workspaceId: "w", sessionId: "s", definition: {} as never },
      })
    ).resolves.toBe('[{"id":"p"}]')
  })

  it("reads shared inbox pages with the caller's session binding", async () => {
    const page = {
      workspaceId: "w2",
      userId: "u",
      sessionId: "s2",
      entries: [],
      nextCursor: null,
    }
    reply("POST", "/api/workspace/inbox", () => json(page))

    await expect(
      loadSharedInbox({
        data: { workspaceId: "w2", sessionId: "s2", cursor: "c" },
      })
    ).resolves.toEqual(page)
    expect(sent().filter((route) => route.method === "POST")).toEqual([
      {
        method: "POST",
        url: "/api/workspace/inbox",
        body: { workspaceId: "w2", sessionId: "s2", cursor: "c" },
      },
    ])
  })

  it("binds commands that omit the session to the current workspace", async () => {
    reply("POST", "/api/workspace/calls", () => json({ calls: [] }))
    reply("POST", "/api/workspace/calls/sync", () => json(2))

    await loadCalls({
      data: { teamId: "00000000-0000-4000-8000-000000000001" },
    })
    await expect(syncMeetingCalls()).resolves.toBe(2)
    expect(sent().filter((route) => route.method === "POST")).toEqual([
      {
        method: "POST",
        url: "/api/workspace/calls",
        body: {
          workspaceId: "w",
          sessionId: "s",
          teamId: "00000000-0000-4000-8000-000000000001",
        },
      },
      {
        method: "POST",
        url: "/api/workspace/calls/sync",
        body: { workspaceId: "w", sessionId: "s" },
      },
    ])
  })

  it("returns loop policy refusals in-band", async () => {
    reply("POST", "/api/workspace/loops", () =>
      json({ code: "INVALID_LOOP", message: "This loop is paused." }, 400)
    )

    await expect(
      persistTeamLoop({
        data: {
          workspaceId: "w",
          sessionId: "s",
          teamId: "00000000-0000-4000-8000-000000000001",
          commandKey: "00000000-0000-4000-8000-000000000002",
          command: {} as never,
        },
      })
    ).resolves.toBe('{"status":"rejected","message":"This loop is paused."}')
  })

  it("reports workflow deliveries only when renewing an invitation", async () => {
    reply("POST", "/api/workspace/invitations", () =>
      json({ ok: true, delivery: { state: "sent-synchronously" } })
    )
    reply("POST", "/api/workspace/invitations/cancel", () =>
      json({ code: "FORBIDDEN", message: "Only admins can cancel." }, 403)
    )

    await expect(
      manageWorkspaceAccess({
        data: { action: "renew-invitation", email: "a@b.test", role: "member" },
      })
    ).resolves.toEqual({ ok: true, delivery: undefined })
    await expect(
      manageWorkspaceAccess({
        data: { action: "cancel-invitation", invitationId: "i" },
      })
    ).resolves.toEqual({ ok: false, message: "Only admins can cancel." })
    expect(
      sent().find((route) => route.url.endsWith("/invitations"))?.body
    ).toEqual({ email: "a@b.test", role: "member", resend: true })
  })
})
