// @vitest-environment node
import { createHash } from "node:crypto"
import { readFileSync } from "node:fs"
import { resolve } from "node:path"
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest"

import { setupDesktopAuth } from "../main/desktop-auth"

// Runs Electron's desktop sign-in (`setupDesktopAuth` over the real
// `@better-auth/electron` client) against `desktop-auth-contract.json`. The
// Tauri host's Rust port asserts the same fixture in
// rust/crates/forge-desktop/src/auth/tests.rs.

type StoredJar = Record<string, { value: string; expires: string | null }>

type Fixture = {
  appOrigin: string
  scheme: string
  now: string
  exchange: {
    state: string
    verifier: string
    code: string
    callback: string
    request: { url: string; body: Record<string, string> }
    setCookie: Array<string>
    jar: StoredJar
    cookieHeader: string
    rendererCookies: Array<[string, string]>
  }
  jarMerges: Array<{
    name: string
    previous: StoredJar | null
    setCookie: Array<string>
    jar: StoredJar
    cookieHeader: string
  }>
}

const fixture = JSON.parse(
  readFileSync(
    resolve(import.meta.dirname, "desktop-auth-contract.json"),
    "utf8"
  )
) as Fixture

const electron = vi.hoisted(() => {
  type FakeWindow = {
    id: number
    isDestroyed: () => boolean
    webContents: { send: (...args: Array<unknown>) => void }
  }
  const windows: Array<FakeWindow> = []
  const store = new Map<string, unknown>()
  const openExternal = vi.fn((_url: string) => Promise.resolve())
  const module = {
    app: {
      userAgentFallback: "Forge-Electron-Test",
      whenReady: () => new Promise(() => {}),
    },
    BrowserWindow: {
      fromId: (id: number) => windows.find((window) => window.id === id),
      getAllWindows: () => windows,
    },
    ipcMain: { handle: () => {} },
    net: {},
    protocol: { registerSchemesAsPrivileged: () => {}, handle: () => {} },
    safeStorage: {
      isEncryptionAvailable: () => true,
      encryptString: (value: string) => Buffer.from(value, "utf8"),
      decryptString: (value: Buffer) => value.toString("utf8"),
    },
    session: {},
    shell: { openExternal },
    webContents: {
      getFocusedWebContents: () => windows[0]?.webContents ?? null,
    },
  }
  return { module, openExternal, store, windows }
})

vi.mock("electron", () => ({ default: electron.module, ...electron.module }))
vi.mock("@better-auth/electron/storage", () => ({
  storage: () => ({
    getItem: (key: string) => electron.store.get(key) ?? null,
    setItem: (key: string, value: unknown) => electron.store.set(key, value),
  }),
}))

const verifiers = Symbol.for("better-auth:electron")
const user = {
  id: "user-1",
  name: "Dev",
  email: "dev@example.test",
  emailVerified: true,
  image: null,
  createdAt: "2026-12-01T00:00:00.000Z",
  updatedAt: "2026-12-01T00:00:00.000Z",
}

type Recorded = {
  url: string
  method: string
  headers: Headers
  body: string | null
}

let requests: Array<Recorded> = []
let respondWithCookies: Array<string> = []

function stubServer() {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const request = new Request(input, init)
      requests.push({
        url: request.url,
        method: request.method,
        headers: request.headers,
        body: request.method === "GET" ? null : await request.text(),
      })
      const headers = new Headers({ "content-type": "application/json" })
      for (const cookie of respondWithCookies)
        headers.append("set-cookie", cookie)
      const body = request.url.endsWith("/get-session")
        ? { session: { id: "session-1" }, user }
        : { token: "session-1", user }
      return new Response(JSON.stringify(body), { status: 200, headers })
    })
  )
}

function fakeWindow(id: number) {
  const window = {
    id,
    isDestroyed: () => false,
    webContents: { send: vi.fn() },
  }
  electron.windows.push(window)
  return window
}

function rendererSession() {
  const set = vi.fn((_cookie: { name: string; value: string }) =>
    Promise.resolve()
  )
  return {
    set,
    session: {
      cookies: {
        get: () => Promise.resolve([]),
        remove: () => Promise.resolve(),
        flushStore: () => Promise.resolve(),
        set,
      },
    },
  }
}

function storedJar() {
  const item = electron.store.get("forge.cookie")
  return Buffer.from(String(item), "base64").toString("utf8")
}

function encryptedJar(jar: StoredJar) {
  return Buffer.from(JSON.stringify(jar), "utf8").toString("base64")
}

function setup() {
  return setupDesktopAuth(fixture.appOrigin, fixture.scheme, () => null)
}

beforeAll(() => {
  Object.defineProperty(process, "type", {
    value: "browser",
    configurable: true,
  })
})

beforeEach(() => {
  requests = []
  respondWithCookies = []
  electron.store.clear()
  electron.windows.length = 0
  electron.openExternal.mockClear()
  vi.useFakeTimers({ toFake: ["Date"] })
  vi.setSystemTime(new Date(fixture.now))
  stubServer()
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe("desktop sign-in contract", () => {
  it("opens the browser page with a padded S256 challenge", async () => {
    const auth = setup()
    const initiator = fakeWindow(1)
    await auth.begin(initiator as never, "/inbox")

    const opened = new URL(electron.openExternal.mock.calls[0]![0])
    expect(`${opened.origin}${opened.pathname}`).toBe(
      `${fixture.appOrigin}/auth/desktop`
    )
    expect([...opened.searchParams.keys()]).toEqual([
      "callback_protocol",
      "client_id",
      "code_challenge",
      "code_challenge_method",
      "state",
    ])
    expect(opened.searchParams.get("callback_protocol")).toBe(fixture.scheme)
    expect(opened.searchParams.get("client_id")).toBe("electron")
    expect(opened.searchParams.get("code_challenge_method")).toBe("S256")

    const state = opened.searchParams.get("state")!
    expect(state).toMatch(/^[A-Za-z0-9]{16}$/)
    const verifier = (
      Reflect.get(globalThis, verifiers) as Map<string, string>
    ).get(state)!
    expect(verifier).toHaveLength(fixture.exchange.verifier.length)
    expect(verifier.endsWith("=")).toBe(true)
    expect(opened.searchParams.get("code_challenge")).toBe(
      `${createHash("sha256").update(verifier).digest("base64url")}=`
    )
  })

  it("redeems the shared authorization code and adopts its cookies", async () => {
    const auth = setup()
    const initiator = fakeWindow(1)
    await auth.begin(initiator as never, "/inbox")
    const state = Reflect.get(globalThis, verifiers) as Map<string, string>
    state.clear()
    state.set(fixture.exchange.state, fixture.exchange.verifier)

    respondWithCookies = fixture.exchange.setCookie
    await auth.complete(fixture.exchange.code)

    const redeem = requests[0]!
    expect(redeem.url).toBe(fixture.exchange.request.url)
    expect(redeem.method).toBe("POST")
    expect(redeem.body).toBe(JSON.stringify(fixture.exchange.request.body))
    expect(redeem.headers.get("electron-origin")).toBe(`${fixture.scheme}:/`)
    expect(redeem.headers.get("x-skip-oauth-proxy")).toBe("true")
    expect(initiator.webContents.send).toHaveBeenCalledWith(
      "better-auth:authenticated",
      expect.objectContaining({ id: "user-1" })
    )
    expect(storedJar()).toBe(JSON.stringify(fixture.exchange.jar))

    respondWithCookies = []
    const renderer = rendererSession()
    await expect(
      auth.adopt(renderer.session as never, initiator as never)
    ).resolves.toEqual({ returnTo: "/inbox" })
    expect(requests[1]!.headers.get("cookie")).toBe(
      fixture.exchange.cookieHeader
    )
    expect(
      renderer.set.mock.calls.map(([cookie]) => [cookie.name, cookie.value])
    ).toEqual(fixture.exchange.rendererCookies)
    // The Rust host sets the same attributes (`WebviewCookies::set`).
    expect(renderer.set.mock.calls[0]![0]).toMatchObject({
      url: `${fixture.appOrigin}/`,
      path: "/",
      httpOnly: true,
      secure: true,
      sameSite: "lax",
    })
  })

  it("rejects a callback token whose verifier is gone", async () => {
    const auth = setup()
    await expect(auth.complete(fixture.exchange.code)).rejects.toThrow(
      "Code verifier not found."
    )
    expect(requests).toHaveLength(0)
  })

  for (const merge of fixture.jarMerges) {
    it(`merges response cookies: ${merge.name}`, async () => {
      const auth = setup()
      fakeWindow(1)
      if (merge.previous) {
        electron.store.set("forge.cookie", encryptedJar(merge.previous))
      }
      respondWithCookies = merge.setCookie
      const renderer = rendererSession()
      await auth
        .adopt(renderer.session as never, fakeWindow(2) as never)
        .catch(() => {})
      expect(storedJar()).toBe(JSON.stringify(merge.jar))

      respondWithCookies = []
      await auth
        .adopt(renderer.session as never, fakeWindow(3) as never)
        .catch(() => {})
      expect(requests[1]!.headers.get("cookie")).toBe(merge.cookieHeader)
    })
  }
})
