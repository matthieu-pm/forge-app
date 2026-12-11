import { createServerFn } from "@tanstack/react-start"
import { provideStart } from "@/lib/server-transport/transport"
import { loadWorkspaceBilling } from "./billing-state"

export const loadWorkspaceBillingOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const [{ getRequest }, { getWorkspaceBillingForRequest }] = await Promise.all(
    [import("@tanstack/react-start/server"), import("@/lib/billing-server")]
  )
  return getWorkspaceBillingForRequest(getRequest())
})

provideStart(loadWorkspaceBilling, loadWorkspaceBillingOnStart)
