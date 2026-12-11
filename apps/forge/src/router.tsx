import { createRouter as createTanStackRouter } from "@tanstack/react-router"
import { appRouterOptions, connectRouterToSession } from "./app-router"
import { routeTree } from "./routeTree.gen"
import "./lib/server-transport/start-functions"

export function getRouter() {
  const router = createTanStackRouter({ routeTree, ...appRouterOptions })
  connectRouterToSession(router)
  return router
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof getRouter>
  }
}
