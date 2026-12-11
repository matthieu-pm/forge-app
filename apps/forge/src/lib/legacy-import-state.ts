import {
  serverCall,
  rustRequest,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./legacy-import-state.start"
export const loadLegacyPreviewContext = serverCall<
  typeof Start.loadLegacyPreviewContextOnStart
>(loadLegacyPreviewContextOnRust)

async function loadLegacyPreviewContextOnRust(): Promise<
  CallResult<typeof Start.loadLegacyPreviewContextOnStart>
> {
  return rustRequest("GET", "/api/workspace/imports/preview-context")
}
