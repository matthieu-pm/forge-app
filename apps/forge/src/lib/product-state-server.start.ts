import { createServerFn } from "@tanstack/react-start"
import { productStateCommandSchema } from "./product-state-contract"
import { provideStart } from "@/lib/server-transport/transport"
import {
  loadProductStateRequest,
  persistProductState,
} from "./product-state-server"

export const loadProductStateRequestOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const [{ getRequest, setResponseHeader }, { requireSessionActor }, service] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/product-state/product-state.server"),
    ])
  setResponseHeader("Cache-Control", "private, no-store")
  return service.readProductState(await requireSessionActor(getRequest()))
})

export const persistProductStateOnStart = createServerFn({ method: "POST" })
  .validator(productStateCommandSchema)
  .handler(async ({ data }) => {
    const [
      { getRequest, setResponseHeader },
      { requireSessionActor },
      service,
    ] = await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/product-state/product-state.server"),
    ])
    setResponseHeader("Cache-Control", "private, no-store")
    return service.saveProductState(
      await requireSessionActor(getRequest()),
      data
    )
  })

provideStart(loadProductStateRequest, loadProductStateRequestOnStart)
provideStart(persistProductState, persistProductStateOnStart)
