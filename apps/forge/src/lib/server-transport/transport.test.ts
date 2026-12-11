import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import {
  SERVER_CALL_FAILED,
  ServerCallError,
  inBand,
  rustCommand,
  rustRequest,
  provideStart,
  serverCall,
  serverTransport,
} from "./transport"
import { retireProtectedSession } from "@/lib/protected-session"

const fetchMock = vi.fn<typeof fetch>()

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  })
}

beforeEach(() => {
  vi.stubGlobal("fetch", fetchMock)
})
afterEach(() => {
  fetchMock.mockReset()
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
})

describe("serverTransport", () => {
  it("keeps the Start server functions unless Rust is selected", () => {
    expect(serverTransport()).toBe("start")
    vi.stubEnv("VITE_FORGE_SERVER_TRANSPORT", "rust")
    expect(serverTransport()).toBe("rust")
  })

  it("routes each call to the selected transport with the same arguments", async () => {
    const start = vi.fn(async (options: { data: number }) => options.data + 1)
    const rust = vi.fn(async (options: { data: number }) => options.data + 2)
    const call = serverCall<typeof start>(rust)
    provideStart(call, start)

    await expect(call({ data: 1 })).resolves.toBe(2)
    vi.stubEnv("VITE_FORGE_SERVER_TRANSPORT", "rust")
    await expect(call({ data: 1 })).resolves.toBe(3)
    expect(start).toHaveBeenCalledOnce()
    expect(rust).toHaveBeenCalledWith({ data: 1 })
  })

  it("rejects a Start call that this build did not register", async () => {
    const call = serverCall<(options: { data: number }) => Promise<number>>(
      async (options) => options.data
    )

    await expect(call({ data: 1 })).rejects.toThrow(
      "This server call has no TanStack Start implementation in this build."
    )
    vi.stubEnv("VITE_FORGE_SERVER_TRANSPORT", "rust")
    await expect(call({ data: 1 })).resolves.toBe(1)
  })
})

describe("rustRequest", () => {
  it("sends a same-origin JSON request and drops empty query values", async () => {
    fetchMock.mockResolvedValueOnce(json({ ok: true }))

    await expect(
      rustRequest("POST", "/api/workspace/teams", {
        query: { cursor: null, limit: 5, lifecycle: undefined },
        body: { name: "Core" },
      })
    ).resolves.toEqual({ ok: true })

    const [url, init] = fetchMock.mock.calls[0]
    expect(url).toBe("/api/workspace/teams?limit=5")
    expect(init).toMatchObject({
      method: "POST",
      credentials: "same-origin",
      body: JSON.stringify({ name: "Core" }),
      headers: {
        accept: "application/json",
        "content-type": "application/json",
      },
    })
    expect(init?.signal).toBeInstanceOf(AbortSignal)
  })

  it("surfaces failures with the sanitized message the UI already shows", async () => {
    fetchMock.mockResolvedValueOnce(
      json({ code: "FORBIDDEN", message: "No access." }, 403)
    )
    const failure = rustRequest("GET", "/api/workspace/members")

    await expect(failure).rejects.toBeInstanceOf(ServerCallError)
    await expect(failure).rejects.toMatchObject({
      message: SERVER_CALL_FAILED,
      status: 403,
      code: "FORBIDDEN",
      detail: "No access.",
    })
  })

  it("keeps the HTTP status when a failure has no JSON body", async () => {
    fetchMock.mockResolvedValueOnce(
      new Response("bad gateway", { status: 502, statusText: "Bad Gateway" })
    )

    await expect(rustRequest("GET", "/api/x")).rejects.toMatchObject({
      status: 502,
      code: "HTTP_ERROR",
      detail: "Bad Gateway",
    })
  })

  it("rejects a response that lands after the protected session changed", async () => {
    let respond!: (response: Response) => void
    fetchMock.mockReturnValueOnce(
      new Promise<Response>((resolve) => {
        respond = resolve
      })
    )
    const request = rustRequest("GET", "/api/workspace/features")
    retireProtectedSession()
    respond(json({}))

    await expect(request).rejects.toThrow("The active session changed.")
  })
})

describe("rustCommand", () => {
  it("adds the workspace and session once per protected-session epoch", async () => {
    retireProtectedSession()
    fetchMock.mockImplementation(async (input) =>
      String(input) === "/api/workspace/features"
        ? json({
            workspaceId: "w1",
            sessionId: "s1",
            userId: "u",
            features: {},
          })
        : json({ saved: true })
    )

    await rustCommand("/api/workspace/calls", { teamId: "t" })
    await rustCommand("/api/workspace/calls/sync")
    const bodies = fetchMock.mock.calls
      .filter(([input]) => String(input) !== "/api/workspace/features")
      .map(([, init]) => JSON.parse(String(init?.body)))
    expect(bodies).toEqual([
      { workspaceId: "w1", sessionId: "s1", teamId: "t" },
      { workspaceId: "w1", sessionId: "s1" },
    ])
    expect(
      fetchMock.mock.calls.filter(
        ([input]) => String(input) === "/api/workspace/features"
      )
    ).toHaveLength(1)

    retireProtectedSession()
    await rustCommand("/api/workspace/calls/sync")
    expect(
      fetchMock.mock.calls.filter(
        ([input]) => String(input) === "/api/workspace/features"
      )
    ).toHaveLength(2)
  })
})

describe("inBand", () => {
  it("maps refusals in-band but keeps authentication failures thrown", async () => {
    const refusal = (error: ServerCallError) => ({
      ok: false as const,
      message: error.detail,
    })

    await expect(
      inBand(Promise.reject(new ServerCallError(400, "X", "Bad.")), refusal)
    ).resolves.toEqual({ ok: false, message: "Bad." })
    await expect(
      inBand(
        Promise.reject(new ServerCallError(401, "UNAUTHORIZED", "Sign in.")),
        refusal
      )
    ).rejects.toMatchObject({ status: 401 })
    await expect(
      inBand(Promise.reject(new Error("offline")), refusal)
    ).rejects.toThrow("offline")
  })
})
