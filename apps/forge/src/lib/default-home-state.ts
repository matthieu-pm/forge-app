import {
  serverCall,
  rustRequest,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./default-home-state.start"
export const loadDefaultHome = serverCall<typeof Start.loadDefaultHomeOnStart>(
  loadDefaultHomeOnRust
)

async function loadDefaultHomeOnRust(): Promise<
  CallResult<typeof Start.loadDefaultHomeOnStart>
> {
  return rustRequest("GET", "/api/workspace/default-home")
}
