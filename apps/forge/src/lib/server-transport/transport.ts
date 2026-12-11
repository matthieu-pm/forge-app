import {
  inProtectedSession,
  protectedSessionEpoch,
} from "@/lib/protected-session"

/**
 * Which backend serves the retained UI's server calls in the browser.
 * `start` keeps the TanStack Start server functions (the behavioral reference);
 * `rust` sends typed same-origin requests to the Rust service.
 */
export type ServerTransport = "start" | "rust"

export function serverTransport(): ServerTransport {
  if (typeof window === "undefined") return "start"
  return import.meta.env.VITE_FORGE_SERVER_TRANSPORT === "rust"
    ? "rust"
    : "start"
}

/** The message every failed server call has always surfaced to components. */
export const SERVER_CALL_FAILED = "The request could not be completed."

/**
 * A failed Rust call. Its message matches the sanitized server-function error
 * the UI already handles; status and code stay available to callers.
 */
export class ServerCallError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    readonly detail: string
  ) {
    super(SERVER_CALL_FAILED)
    this.name = "ServerCallError"
  }
}

/** JSON as it crosses the wire: dates arrive as ISO strings. */
export type Wire<T> = T extends Date
  ? string
  : T extends ReadonlyArray<infer Item>
    ? Array<Wire<Item>>
    : T extends object
      ? { [Key in keyof T]: Wire<T[Key]> }
      : T

type Query = Record<string, string | number | boolean | null | undefined>

export type RustRequest = {
  query?: Query
  body?: unknown
}

function url(path: string, query?: Query) {
  if (!query) return path
  const search = new URLSearchParams()
  for (const [key, value] of Object.entries(query)) {
    if (value !== undefined && value !== null) search.set(key, String(value))
  }
  const encoded = search.toString()
  return encoded ? `${path}?${encoded}` : path
}

async function errorOf(response: Response) {
  let code = "HTTP_ERROR"
  let detail = response.statusText
  try {
    const body = (await response.json()) as {
      code?: unknown
      message?: unknown
    }
    if (typeof body.code === "string") code = body.code
    if (typeof body.message === "string") detail = body.message
  } catch {
    // Non-JSON failures (for example a proxy error page) keep the HTTP status.
  }
  return new ServerCallError(response.status, code, detail)
}

/**
 * Sends one same-origin request to the Rust service inside the protected
 * session fence, so a sign-out or workspace switch aborts it like a server
 * function call.
 */
export function rustRequest<T>(
  method: "GET" | "POST",
  path: string,
  request: RustRequest = {}
): Promise<T> {
  return inProtectedSession(async (signal) => {
    const response = await fetch(url(path, request.query), {
      method,
      credentials: "same-origin",
      signal,
      headers:
        request.body === undefined
          ? { accept: "application/json" }
          : {
              accept: "application/json",
              "content-type": "application/json",
            },
      body:
        request.body === undefined ? undefined : JSON.stringify(request.body),
    })
    if (!response.ok) throw await errorOf(response)
    return (await response.json()) as T
  })
}

/** A Rust error that callers map to an in-band result instead of throwing. */
export function isServerCallError(
  error: unknown,
  match?: { status?: number | Array<number>; code?: string | Array<string> }
): error is ServerCallError {
  if (!(error instanceof ServerCallError)) return false
  const statuses = match?.status === undefined ? [] : [match.status].flat()
  const codes = match?.code === undefined ? [] : [match.code].flat()
  return (
    (!statuses.length || statuses.includes(error.status)) &&
    (!codes.length || codes.includes(error.code))
  )
}

/** The `data` a server function call accepts. */
export type CallData<Call extends (...args: Array<any>) => unknown> =
  NonNullable<Parameters<Call>[0]> extends { data?: infer Data } ? Data : never

/** What a server function call resolves to. */
export type CallResult<Call extends (...args: Array<any>) => unknown> = Awaited<
  ReturnType<Call>
>

type ServerCallFunction = (...args: Array<any>) => Promise<any>

const startCalls = new WeakMap<ServerCallFunction, ServerCallFunction>()

/**
 * Keeps a server call's exported shape while choosing its transport per call.
 * `Call` is the TanStack Start server function type. The Rust implementation
 * must accept and return exactly what it does, so consumers cannot observe
 * which backend answered. The Start function itself lives in a `*.start.ts`
 * companion that only the Start build imports (see `provideStart`), so the
 * standalone SPA bundle never contains it.
 */
export function serverCall<Call extends ServerCallFunction>(
  rust: (...args: Parameters<Call>) => Promise<CallResult<Call>>
): Call {
  const call = ((...args: Parameters<Call>) => {
    if (serverTransport() === "rust") return rust(...args)
    const start = startCalls.get(call)
    if (!start)
      return Promise.reject(
        new Error(
          "This server call has no TanStack Start implementation in this build."
        )
      )
    return start(...args)
  }) as Call
  return call
}

/**
 * Registers the TanStack Start server function behind a `serverCall`. Only
 * `*.start.ts` companions call this, and only the Start router imports them.
 */
export function provideStart<Call extends ServerCallFunction>(
  call: Call,
  start: NoInfer<Call>
) {
  startCalls.set(call, start)
}

/** The `data` argument a server function call was given. */
export function dataOf<Input>(options: { data: Input } | undefined): Input {
  return options?.data as Input
}

export type SessionContext = { workspaceId: string; sessionId: string }

let sessionContext:
  { epoch: number; value: Promise<SessionContext> } | undefined

/**
 * The workspace and session the Rust command endpoints fence writes against.
 * Read once per protected-session epoch, so a sign-out or workspace switch
 * reads it again.
 */
export function rustSessionContext(): Promise<SessionContext> {
  const epoch = protectedSessionEpoch()
  if (sessionContext?.epoch === epoch) return sessionContext.value
  const value = rustRequest<SessionContext>(
    "GET",
    "/api/workspace/features"
  ).then(({ workspaceId, sessionId }) => ({ workspaceId, sessionId }))
  sessionContext = { epoch, value }
  value.catch(() => {
    if (sessionContext?.value === value) sessionContext = undefined
  })
  return value
}

/** POSTs a command body with the current workspace and session added. */
export async function rustCommand<T>(path: string, body: object = {}) {
  return rustRequest<T>("POST", path, {
    body: { ...(await rustSessionContext()), ...body },
  })
}

/**
 * Turns a Rust refusal into the in-band result the server function returned
 * for it. Authentication failures still throw, like the session check that ran
 * before the server function's own try block.
 */
export async function inBand<T, Refusal>(
  call: Promise<T>,
  refusal: (error: ServerCallError) => Refusal
): Promise<T | Refusal> {
  try {
    return await call
  } catch (error) {
    if (!(error instanceof ServerCallError) || error.status === 401) throw error
    return refusal(error)
  }
}
