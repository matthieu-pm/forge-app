// Local HTTPS origins for packaged acceptance of the Tauri host.
//
// - App origin (FORGE_ACCEPTANCE_APP_PORT): `/api/*` goes to the real Rust
//   server. With FORGE_ACCEPTANCE_UI=react, every path does, and Rust serves the
//   built React SPA (FORGE_SPA_DIR); WebSocket upgrades are passed through.
//   Otherwise every other path is a fixture page standing in for the React UI,
//   served with the headers the Rust server returned for the same request, so
//   the desktop CSP the host sees is the server's own.
// - Download origin (FORGE_ACCEPTANCE_DOWNLOAD_PORT): a fake R2 bucket with the
//   S3 calls `upload-candidate.ts` makes (path-style PUT and HEAD) and public
//   GETs, as the R2 custom domain serves them.
//
// Every request is appended to FORGE_ACCEPTANCE_LOG as one JSON line.
import { createHash } from "node:crypto"
import { appendFileSync, existsSync, mkdirSync, readFileSync } from "node:fs"
import { dirname, join, resolve } from "node:path"

const required = (name: string) => {
  const value = process.env[name]
  if (!value) throw new Error(`${name} is required.`)
  return value
}

const fixtures = resolve(import.meta.dir, "fixture")
const rustOrigin = required("FORGE_ACCEPTANCE_RUST_ORIGIN")
const store = required("FORGE_ACCEPTANCE_STORE")
const logPath = required("FORGE_ACCEPTANCE_LOG")
const bucket = required("R2_DESKTOP_RELEASE_BUCKET")
const tls = {
  cert: readFileSync(required("FORGE_ACCEPTANCE_TLS_CERT"), "utf8"),
  key: readFileSync(required("FORGE_ACCEPTANCE_TLS_KEY"), "utf8"),
}

function record(entry: Record<string, unknown>) {
  appendFileSync(logPath, `${JSON.stringify({ at: new Date().toISOString(), ...entry })}\n`)
}

// The file-preview policy from forge-server `files/render.rs`, for the
// stand-in preview document; the real route sends exactly this.
const previewPolicy =
  "sandbox; default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'; script-src 'none'; style-src 'unsafe-inline'; img-src data:; object-src 'none'; frame-src 'none'; connect-src 'none'"

async function forward(request: Request, path: string) {
  const headers = new Headers(request.headers)
  headers.delete("host")
  const body = ["GET", "HEAD"].includes(request.method) ? undefined : await request.arrayBuffer()
  return fetch(`${rustOrigin}${path}`, {
    method: request.method,
    headers,
    body,
    redirect: "manual",
  })
}

function copyHeaders(upstream: Headers) {
  const headers = new Headers()
  for (const [name, value] of upstream) {
    if (["content-length", "content-encoding", "transfer-encoding", "set-cookie"].includes(name)) continue
    headers.append(name, value)
  }
  for (const cookie of upstream.getSetCookie()) headers.append("set-cookie", cookie)
  return headers
}

type Upgrade = { path: string; headers: Record<string, string>; upstream?: WebSocket; queue: (string | Buffer)[] }
type Handler = (request: Request, server: Bun.Server) => Promise<Response | undefined>

function serveLoopback(port: number, fetch: Handler) {
  for (const hostname of ["127.0.0.1", "::1"]) {
    Bun.serve<Upgrade, never>({
      hostname,
      port,
      tls,
      fetch,
      websocket: {
        open(client) {
          const upstream = new WebSocket(`${rustOrigin.replace(/^http/, "ws")}${client.data.path}`, {
            headers: client.data.headers,
          } as unknown as string[])
          client.data.upstream = upstream
          upstream.binaryType = "arraybuffer"
          upstream.onopen = () => {
            for (const message of client.data.queue.splice(0)) upstream.send(message)
          }
          upstream.onmessage = (event) =>
            client.send(typeof event.data === "string" ? event.data : new Uint8Array(event.data as ArrayBuffer))
          upstream.onclose = (event) => client.close(event.code === 1005 ? 1000 : event.code, event.reason)
          upstream.onerror = () => client.close(1011, "upstream error")
        },
        message(client, message) {
          const upstream = client.data.upstream
          if (upstream?.readyState === WebSocket.OPEN) upstream.send(message)
          else client.data.queue.push(message)
        },
        close(client) {
          client.data.upstream?.close()
        },
      },
    })
  }
}

const reactUi = process.env.FORGE_ACCEPTANCE_UI === "react"

serveLoopback(Number(required("FORGE_ACCEPTANCE_APP_PORT")), async (request, server) => {
    const url = new URL(request.url)
    const path = url.pathname + url.search
    const userAgent = request.headers.get("user-agent") ?? ""
    if (request.headers.get("upgrade")?.toLowerCase() === "websocket") {
      const headers: Record<string, string> = {}
      for (const name of ["cookie", "user-agent", "origin"]) {
        const value = request.headers.get(name)
        if (value) headers[name] = value
      }
      record({ origin: "app", method: "WS", path, desktop: userAgent.includes("Forge-Desktop/") })
      if (server.upgrade(request, { data: { path, headers, queue: [] } })) return undefined
      return new Response("WebSocket upgrade failed.", { status: 400 })
    }
    if (url.pathname === "/acceptance/log" && request.method === "POST") {
      record({ origin: "app", method: "LOG", fixture: (await request.text()).slice(0, 2000) })
      return new Response(null, { status: 204 })
    }
    if (url.pathname.startsWith("/api/") || reactUi) {
      const response = await forward(request, path)
      const html = response.headers.get("content-type")?.startsWith("text/html")
      record({
        origin: "app",
        method: request.method,
        path,
        status: response.status,
        desktop: userAgent.includes("Forge-Desktop/"),
        updater: url.pathname.startsWith("/api/desktop/updates/"),
        ...(html ? { document: "spa", csp: response.headers.get("content-security-policy") } : {}),
      })
      return new Response(response.body, {
        status: response.status,
        headers: copyHeaders(response.headers),
      })
    }
    // The Rust server has no document routes yet (4b), so it answers 404 with
    // the headers it applies to every response for this user agent.
    const probe = await forward(new Request(request.url, { headers: request.headers }), path)
    await probe.body?.cancel()
    const headers = copyHeaders(probe.headers)
    headers.set("content-type", "text/html; charset=utf-8")
    headers.set("cache-control", "no-store")
    let file = "index.html"
    if (url.pathname === "/auth/desktop") file = "auth-desktop.html"
    if (url.pathname === "/preview/sample") {
      headers.set("content-security-policy", previewPolicy)
      record({ origin: "app", method: request.method, path, status: 200, document: "preview" })
      return new Response("<p style=\"font:13px sans-serif\">Same-origin preview loaded</p>", { headers })
    }
    record({
      origin: "app",
      method: request.method,
      path,
      status: 200,
      document: file,
      desktop: userAgent.includes("Forge-Desktop/"),
      csp: headers.get("content-security-policy"),
    })
    return new Response(Bun.file(join(fixtures, file)), { headers })
})

function objectPath(key: string) {
  const path = resolve(store, key)
  if (!path.startsWith(`${resolve(store)}/`)) throw new Error("Unsafe object key.")
  return path
}

function metadataOf(key: string) {
  return JSON.parse(readFileSync(`${objectPath(key)}.meta.json`, "utf8")) as {
    sha256: string
    contentType: string
    size: number
  }
}

serveLoopback(Number(required("FORGE_ACCEPTANCE_DOWNLOAD_PORT")), async (request) => {
    const url = new URL(request.url)
    const path = decodeURIComponent(url.pathname)
    // The S3 client addresses the bucket by virtual host on a named endpoint.
    const virtualHost = (request.headers.get("host") ?? "").startsWith(`${bucket}.`)
    const respond = (status: number, body?: BodyInit | null, headers?: HeadersInit) => {
      record({ origin: "download", method: request.method, path, status })
      return new Response(body, { status, headers })
    }
    if (path === "/preview.html") {
      return respond(200, "<p style=\"font:13px sans-serif\">Cross-origin preview loaded</p>", {
        "content-type": "text/html",
      })
    }
    const bucketPrefix = `/${bucket}/`
    if ((virtualHost || path.startsWith(bucketPrefix)) && (request.method === "PUT" || request.method === "HEAD")) {
      const key = virtualHost ? path.slice(1) : path.slice(bucketPrefix.length)
      const target = objectPath(key)
      if (request.method === "HEAD") {
        if (!existsSync(target)) return respond(404)
        const meta = metadataOf(key)
        return respond(200, null, {
          "content-length": String(meta.size),
          "x-amz-meta-sha256": meta.sha256,
        })
      }
      if (request.headers.get("if-none-match") === "*" && existsSync(target)) {
        return respond(412)
      }
      const bytes = new Uint8Array(await request.arrayBuffer())
      const sha256 = createHash("sha256").update(bytes).digest("hex")
      if (request.headers.get("x-amz-meta-sha256") !== sha256) {
        return respond(400, "sha256 metadata does not match the body")
      }
      mkdirSync(dirname(target), { recursive: true })
      await Bun.write(target, bytes)
      await Bun.write(
        `${target}.meta.json`,
        JSON.stringify({
          sha256,
          contentType: request.headers.get("content-type") ?? "application/octet-stream",
          size: bytes.byteLength,
        })
      )
      return respond(200, null, { etag: `"${sha256}"` })
    }
    if (request.method === "GET" && path.startsWith("/desktop/")) {
      const key = path.slice(1)
      if (!existsSync(objectPath(key))) return respond(404)
      const meta = metadataOf(key)
      return respond(200, Bun.file(objectPath(key)), {
        "content-type": meta.contentType,
        "content-length": String(meta.size),
        "x-amz-meta-sha256": meta.sha256,
        "cache-control": "public, max-age=31536000, immutable",
      })
    }
    return respond(404)
})

console.log("Forge acceptance origins are listening.")
