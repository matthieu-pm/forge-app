import { createServerFn } from "@tanstack/react-start"
import {
  serverCall,
  rustRequest,
  type CallResult,
  type Wire,
} from "@/lib/server-transport/transport"

const loadPromotedDesktopReleaseOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const { getPromotedDesktopRelease } =
    await import("@/application/desktop-releases/desktop-release-service.server")
  return getPromotedDesktopRelease()
})
export const loadPromotedDesktopRelease = serverCall(
  loadPromotedDesktopReleaseOnStart,
  loadPromotedDesktopReleaseOnRust
)

async function loadPromotedDesktopReleaseOnRust(): Promise<
  CallResult<typeof loadPromotedDesktopReleaseOnStart>
> {
  return rustRequest<
    Wire<CallResult<typeof loadPromotedDesktopReleaseOnStart>>
  >("GET", "/api/desktop/releases/promoted")
}
