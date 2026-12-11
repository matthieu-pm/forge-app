import type { HostRuntime } from "./forge-host"

// Electron's user agent carries `Electron/`; the Tauri host appends
// `Forge-Desktop/<version>` to the WKWebView user agent.
const desktopHostUserAgent = /(?:Electron|Forge-Desktop)\//

export function resolveHostPlatform(
  runtimePlatform: HostRuntime["platform"],
  userAgent: string
): HostRuntime["platform"] {
  if (runtimePlatform !== "web" || !desktopHostUserAgent.test(userAgent)) {
    return runtimePlatform
  }

  if (/Macintosh|Mac OS X/.test(userAgent)) {
    return "macos"
  }

  if (/Windows/.test(userAgent)) {
    return "windows"
  }

  return runtimePlatform
}
