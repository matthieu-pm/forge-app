import { createServerFn } from "@tanstack/react-start"
import { provideStart } from "@/lib/server-transport/transport"
import { loadPromotedDesktopRelease } from "./desktop-release-state"

export const loadPromotedDesktopReleaseOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const { getPromotedDesktopRelease } =
    await import("@/application/desktop-releases/desktop-release-service.server")
  return getPromotedDesktopRelease()
})

provideStart(loadPromotedDesktopRelease, loadPromotedDesktopReleaseOnStart)
