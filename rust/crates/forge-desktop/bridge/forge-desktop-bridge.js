// Tauri counterpart of apps/forge/electron/preload/preload.ts. The host injects
// this script into the main frame of every Forge window and replaces the two
// placeholders below with JSON string literals before injection.
;(function installForgeDesktopBridge() {
  "use strict"

  const appOrigin = "__FORGE_APP_ORIGIN__"
  const hostPlatform = "__FORGE_HOST_PLATFORM__"
  const hostEvent = "forge:host:event"

  if (window.top !== window || window.location.origin !== appOrigin) return
  const internals = window.__TAURI_INTERNALS__
  if (!internals || typeof internals.invoke !== "function") return
  if (Object.prototype.hasOwnProperty.call(window, "forgeDesktop")) return

  if (hostPlatform === "macos") {
    const markHost = () => {
      document.documentElement.dataset.forgeHost = "macos"
    }
    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", markHost, { once: true })
    } else {
      markHost()
    }
  }

  // Tauri rejects with the serialized Rust error (a string); Electron rejects
  // with an Error, which the React UI reads through `error.message`.
  function call(command, input) {
    const args = input === undefined ? {} : { input }
    return Promise.resolve(internals.invoke(command, args)).catch((error) => {
      throw new Error(
        typeof error === "string" && error
          ? error.slice(0, 500)
          : "The Forge desktop host could not complete the request."
      )
    })
  }

  const listeners = new Set()
  let registration = null

  function ensureRegistration() {
    if (registration) return
    const handler = internals.transformCallback((message) => {
      const event = message && message.payload
      for (const listener of Array.from(listeners)) {
        try {
          listener(event)
        } catch (error) {
          console.error("Forge host event listener failed", error)
        }
      }
    })
    registration = Promise.resolve(
      internals.invoke("plugin:event|listen", {
        event: hostEvent,
        target: { kind: "Any" },
        handler,
      })
    ).catch((error) => {
      registration = null
      console.error("Forge could not subscribe to desktop host events", error)
    })
  }

  const bridge = {
    copyText: (value) => call("forge_copy_text", value),
    getRuntime: () => call("forge_get_runtime"),
    openExternal: (url) => call("forge_open_external", url),
    setUnreadCount: (count) => call("forge_set_unread_count", count),
    setThemeSource: (source) => call("forge_set_theme_source", source),
    showNotification: (input) => call("forge_show_notification", input),
    openWindow: (path) => call("forge_open_window", path),
    beginAuth: (input) => call("forge_begin_auth", input),
    completeAuth: (input) => call("forge_complete_auth", input),
    adoptAuthSession: () => call("forge_adopt_auth_session"),
    signOut: () => call("forge_sign_out"),
    listLocalRuntimes: () => call("forge_list_local_runtimes"),
    startLocalRuntimeLogin: (runtimeId) =>
      call("forge_start_local_runtime_login", runtimeId),
    startLocalRuntimeRun: (input) =>
      call("forge_start_local_runtime_run", input),
    cancelLocalRuntimeRun: (runId) =>
      call("forge_cancel_local_runtime_run", runId),
    resolveLocalRuntimeApproval: (input) =>
      call("forge_resolve_local_runtime_approval", input),
    resolveLocalRuntimeToolCall: (input) =>
      call("forge_resolve_local_runtime_tool_call", input),
    subscribe: (listener) => {
      const subscription = (event) => listener(event)
      listeners.add(subscription)
      ensureRegistration()
      return () => {
        listeners.delete(subscription)
      }
    },
  }

  // Like contextBridge, the page receives an immutable object it cannot rewire.
  Object.defineProperty(window, "forgeDesktop", {
    value: Object.freeze(bridge),
    writable: false,
    configurable: false,
    enumerable: true,
  })
})()
