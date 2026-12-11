import {
  serverCall,
  rustRequest,
  type CallResult,
  type Wire,
} from "@/lib/server-transport/transport"
import type * as Start from "./desktop-release-state.start"
export const loadPromotedDesktopRelease = serverCall<
  typeof Start.loadPromotedDesktopReleaseOnStart
>(loadPromotedDesktopReleaseOnRust)

async function loadPromotedDesktopReleaseOnRust(): Promise<
  CallResult<typeof Start.loadPromotedDesktopReleaseOnStart>
> {
  return rustRequest<
    Wire<CallResult<typeof Start.loadPromotedDesktopReleaseOnStart>>
  >("GET", "/api/desktop/releases/promoted")
}
