import { createServerFn } from "@tanstack/react-start"
import { provideStart } from "@/lib/server-transport/transport"
import { getAuthState } from "./auth-state"

export const getAuthStateOnStart = createServerFn({ method: "GET" }).handler(
  async () => {
    const [{ getRequest }, { buildAuthState }] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/lib/auth-server"),
    ])

    return buildAuthState(getRequest())
  }
)

provideStart(getAuthState, getAuthStateOnStart)
