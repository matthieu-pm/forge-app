import { registerProtectedRouteReset } from "./lib/protected-session"
import { onPreferenceSessionInvalidated } from "./lib/preference-session-events"
import type { AnyRouter } from "@tanstack/react-router"

/**
 * Router options both deliveries share: the TanStack Start app passes its
 * generated tree (with API routes), the standalone SPA passes one without.
 */
export const appRouterOptions = {
  scrollRestoration: true,
  defaultPreload: "intent",
  defaultPreloadStaleTime: 30_000,
  defaultStaleTime: 30_000,
} as const

/** Drops cached route data when the protected session changes. */
export function connectRouterToSession(router: AnyRouter) {
  if (typeof window === "undefined") return
  onPreferenceSessionInvalidated(() => {
    for (const match of router.state.matches) match.abortController.abort()
    router.clearCache()
  })
  registerProtectedRouteReset(async () => {
    router.clearCache()
    await router.invalidate({ sync: true })
  })
}
