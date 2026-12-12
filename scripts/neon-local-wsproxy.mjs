// Loopback Neon WebSocket proxy for the reference runner's disposable cluster.
// `@neondatabase/serverless` speaks the PostgreSQL wire protocol inside
// WebSocket frames; this relays them to one local TCP port, like Neon's
// open-source wsproxy. It never forwards anywhere except that port.
//
// Usage: bun scripts/neon-local-wsproxy.mjs <listen-port> <postgres-port>
import { connect } from "node:net"

const [listenPort, postgresPort] = process.argv.slice(2).map(Number)
if (![listenPort, postgresPort].every((port) => port > 0 && port < 65536)) {
  console.error("Usage: neon-local-wsproxy.mjs <listen-port> <postgres-port>")
  process.exit(2)
}
const allowedAddress = `127.0.0.1:${postgresPort}`

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: listenPort,
  fetch(request, server) {
    const url = new URL(request.url)
    if (url.pathname === "/health") return new Response("ok")
    if (url.pathname !== "/v1") return new Response(null, { status: 404 })
    if (url.searchParams.get("address") !== allowedAddress)
      return new Response("Only the runner's local PostgreSQL is reachable.", {
        status: 403,
      })
    if (server.upgrade(request, { data: { pending: [], socket: undefined } }))
      return
    return new Response("WebSocket upgrade required.", { status: 426 })
  },
  websocket: {
    open(ws) {
      const socket = connect({ host: "127.0.0.1", port: postgresPort })
      ws.data.socket = socket
      socket.on("connect", () => {
        for (const chunk of ws.data.pending) socket.write(chunk)
        ws.data.pending = undefined
      })
      socket.on("data", (data) => {
        // Pause TCP reads while the WebSocket's send buffer drains.
        if (ws.send(data) === -1) socket.pause()
      })
      socket.on("error", () => ws.close())
      socket.on("close", () => ws.close())
    },
    drain(ws) {
      ws.data.socket?.resume()
    },
    message(ws, message) {
      const chunk =
        typeof message === "string"
          ? Buffer.from(message)
          : Buffer.from(message)
      if (ws.data.pending) ws.data.pending.push(chunk)
      else ws.data.socket.write(chunk)
    },
    close(ws) {
      ws.data.socket?.destroy()
    },
  },
})

console.log(
  `Neon WebSocket proxy listening on 127.0.0.1:${server.port}, relaying to ${allowedAddress}.`
)
for (const signal of ["SIGTERM", "SIGINT"])
  process.on(signal, () => {
    server.stop(true)
    process.exit(0)
  })
