import { readFileSync } from "node:fs"
import { resolve } from "node:path"
import vm from "node:vm"
import { beforeAll, describe, expect, it, vi } from "vitest"

import { desktopChannels } from "./bridge-contract"
import type { ForgeDesktopBridge, HostEvent } from "../../src/host/forge-host"

// Proves the Tauri host's injected bridge (milestone 4c) exposes the same
// `window.forgeDesktop` shape and wire behavior as the Electron preload.

const electron = vi.hoisted(() => {
  const exposed: Record<string, unknown> = {}
  const listeners = new Map<string, Set<(...args: Array<unknown>) => void>>()
  return {
    exposed,
    listeners,
    invoke: vi.fn((..._args: Array<unknown>) =>
      Promise.resolve("electron-result")
    ),
  }
})

vi.mock("@better-auth/electron/preload", () => ({ setupRenderer: () => {} }))
vi.mock("electron", () => ({
  contextBridge: {
    exposeInMainWorld: (key: string, value: unknown) => {
      electron.exposed[key] = value
    },
  },
  ipcRenderer: {
    invoke: electron.invoke,
    on: (channel: string, handler: (...args: Array<unknown>) => void) => {
      const set = electron.listeners.get(channel) ?? new Set()
      set.add(handler)
      electron.listeners.set(channel, set)
    },
    removeListener: (
      channel: string,
      handler: (...args: Array<unknown>) => void
    ) => {
      electron.listeners.get(channel)?.delete(handler)
    },
  },
}))

const repositoryRoot = resolve(import.meta.dirname, "../../../..")
const desktopCrate = resolve(repositoryRoot, "rust/crates/forge-desktop")
const bridgeSource = readFileSync(
  resolve(desktopCrate, "bridge/forge-desktop-bridge.js"),
  "utf8"
)
const appOrigin = "https://forge.example"

/** Mirrors `bridge_script` in rust/crates/forge-desktop/src/windows.rs. */
function renderBridgeScript(origin: string, platform: string) {
  return bridgeSource
    .replace('"__FORGE_APP_ORIGIN__"', JSON.stringify(origin))
    .replace('"__FORGE_HOST_PLATFORM__"', JSON.stringify(platform))
}

function rustCommandNames() {
  const source = readFileSync(
    resolve(desktopCrate, "src/command_names.rs"),
    "utf8"
  )
  return [...source.matchAll(/"(forge_[a-z_]+)"/g)].map((match) => match[1])
}

type TauriCall = { command: string; args: unknown }

function loadTauriBridge({
  origin = appOrigin,
  pageOrigin = appOrigin,
  subframe = false,
  withInternals = true,
  readyState = "complete",
}: {
  origin?: string
  pageOrigin?: string
  subframe?: boolean
  withInternals?: boolean
  readyState?: string
} = {}) {
  const calls: Array<TauriCall> = []
  const callbacks = new Map<number, (message: unknown) => void>()
  const responses = new Map<string, () => Promise<unknown>>()
  const dataset: Record<string, string> = {}
  const domReady: Array<() => void> = []
  // Share this realm's built-ins so errors and promises compare naturally.
  const context: Record<string, unknown> = {
    console,
    Error,
    Promise,
    Object,
    Array,
    Set,
    location: { origin: pageOrigin },
    document: {
      readyState,
      documentElement: { dataset },
      addEventListener: (_type: string, handler: () => void) =>
        domReady.push(handler),
    },
  }
  context.window = context
  context.top = subframe ? {} : context
  if (withInternals) {
    let nextCallback = 1
    context.__TAURI_INTERNALS__ = {
      invoke: (command: string, args: unknown) => {
        calls.push({ command, args })
        const response = responses.get(command)
        if (response) return response()
        return Promise.resolve(
          command === "plugin:event|listen" ? 7 : `tauri:${command}`
        )
      },
      transformCallback: (callback: (message: unknown) => void) => {
        const id = nextCallback++
        callbacks.set(id, callback)
        return id
      },
    }
  }
  vm.runInContext(
    renderBridgeScript(origin, "macos"),
    vm.createContext(context)
  )
  return {
    bridge: context.forgeDesktop as ForgeDesktopBridge | undefined,
    context,
    calls,
    callbacks,
    responses,
    dataset,
    domReady,
  }
}

const runInput = {
  runtimeId: "codex" as const,
  runId: "00000000-0000-4000-8000-000000000010",
  runtimeSessionId: null,
  modelId: "gpt-codex",
  reasoningEffort: "high" as const,
  message: "Summarize",
  attachments: [],
}

/** Each bridge method, a sample call, and the Electron channel it uses. */
const methodTable: Array<{
  method: keyof ForgeDesktopBridge
  channel: string
  command: string
  args: Array<unknown>
}> = [
  {
    method: "copyText",
    channel: desktopChannels.copyText,
    command: "forge_copy_text",
    args: ["invite"],
  },
  {
    method: "getRuntime",
    channel: desktopChannels.getRuntime,
    command: "forge_get_runtime",
    args: [],
  },
  {
    method: "openExternal",
    channel: desktopChannels.openExternal,
    command: "forge_open_external",
    args: ["https://linear.app"],
  },
  {
    method: "setUnreadCount",
    channel: desktopChannels.setUnreadCount,
    command: "forge_set_unread_count",
    args: [4],
  },
  {
    method: "setThemeSource",
    channel: desktopChannels.setThemeSource,
    command: "forge_set_theme_source",
    args: ["dark"],
  },
  {
    method: "showNotification",
    channel: desktopChannels.showNotification,
    command: "forge_show_notification",
    args: [{ id: "n", title: "T", body: "B", path: "/inbox" }],
  },
  {
    method: "openWindow",
    channel: desktopChannels.openWindow,
    command: "forge_open_window",
    args: ["/settings"],
  },
  {
    method: "beginAuth",
    channel: desktopChannels.beginAuth,
    command: "forge_begin_auth",
    args: [{ returnTo: "/inbox" }],
  },
  {
    method: "completeAuth",
    channel: desktopChannels.completeAuth,
    command: "forge_complete_auth",
    args: [{ token: "code" }],
  },
  {
    method: "adoptAuthSession",
    channel: desktopChannels.adoptAuthSession,
    command: "forge_adopt_auth_session",
    args: [],
  },
  {
    method: "signOut",
    channel: desktopChannels.signOut,
    command: "forge_sign_out",
    args: [],
  },
  {
    method: "listLocalRuntimes",
    channel: desktopChannels.listLocalRuntimes,
    command: "forge_list_local_runtimes",
    args: [],
  },
  {
    method: "startLocalRuntimeLogin",
    channel: desktopChannels.startLocalRuntimeLogin,
    command: "forge_start_local_runtime_login",
    args: ["codex"],
  },
  {
    method: "startLocalRuntimeRun",
    channel: desktopChannels.startLocalRuntimeRun,
    command: "forge_start_local_runtime_run",
    args: [runInput],
  },
  {
    method: "cancelLocalRuntimeRun",
    channel: desktopChannels.cancelLocalRuntimeRun,
    command: "forge_cancel_local_runtime_run",
    args: [runInput.runId],
  },
  {
    method: "resolveLocalRuntimeApproval",
    channel: desktopChannels.resolveLocalRuntimeApproval,
    command: "forge_resolve_local_runtime_approval",
    args: [
      { runId: runInput.runId, approvalId: runInput.runId, decision: "denied" },
    ],
  },
  {
    method: "resolveLocalRuntimeToolCall",
    channel: desktopChannels.resolveLocalRuntimeToolCall,
    command: "forge_resolve_local_runtime_tool_call",
    args: [
      {
        runId: runInput.runId,
        requestId: runInput.runId,
        success: true,
        output: {},
      },
    ],
  },
]

let electronBridge: ForgeDesktopBridge

beforeAll(async () => {
  await import("../preload/preload")
  electronBridge = electron.exposed.forgeDesktop as ForgeDesktopBridge
})

function invokeMethod(
  bridge: ForgeDesktopBridge,
  method: keyof ForgeDesktopBridge,
  args: Array<unknown>
) {
  const fn = bridge[method] as (...values: Array<unknown>) => Promise<unknown>
  return fn(...args)
}

describe("Tauri desktop bridge contract", () => {
  it("exposes exactly the Electron preload's methods in the same order", () => {
    const { bridge } = loadTauriBridge()
    expect(bridge).toBeDefined()
    expect(Object.keys(bridge!)).toEqual(Object.keys(electronBridge))
    for (const key of Object.keys(electronBridge)) {
      expect(typeof Reflect.get(bridge!, key)).toBe("function")
    }
  })

  it("maps every Electron channel onto a Rust command, one to one", () => {
    const channels = Object.entries(desktopChannels)
      .filter(([name]) => name !== "hostEvent")
      .map(([, channel]) => channel)
    expect(methodTable.map((entry) => entry.channel).sort()).toEqual(
      [...channels].sort()
    )
    expect(methodTable.map((entry) => entry.command).sort()).toEqual(
      rustCommandNames().sort()
    )
    expect(methodTable.map((entry) => entry.method).sort()).toEqual(
      Object.keys(electronBridge)
        .filter((key) => key !== "subscribe")
        .sort()
    )
  })

  it("sends the same argument for every method", async () => {
    for (const entry of methodTable) {
      electron.invoke.mockClear()
      await invokeMethod(electronBridge, entry.method, entry.args)
      expect(electron.invoke).toHaveBeenCalledWith(entry.channel, ...entry.args)

      const tauri = loadTauriBridge()
      await expect(
        invokeMethod(tauri.bridge!, entry.method, entry.args)
      ).resolves.toBe(`tauri:${entry.command}`)
      expect(tauri.calls).toEqual([
        {
          command: entry.command,
          args: entry.args.length === 0 ? {} : { input: entry.args[0] },
        },
      ])
    }
  })

  it("rejects with an Error carrying the host's message, like ipcRenderer", async () => {
    const tauri = loadTauriBridge()
    tauri.responses.set("forge_open_window", () =>
      Promise.reject("Expected a canonical Forge route")
    )
    const error = await tauri
      .bridge!.openWindow("/unknown")
      .catch((reason: unknown) => reason)
    expect(error).toBeInstanceOf(Error)
    expect((error as Error).message).toBe("Expected a canonical Forge route")

    tauri.responses.set("forge_get_runtime", () => Promise.reject({ code: 1 }))
    await expect(tauri.bridge!.getRuntime()).rejects.toThrow(
      "The Forge desktop host could not complete the request."
    )
  })

  it("delivers host events to subscribers until they unsubscribe", () => {
    const events: Array<HostEvent> = [
      { type: "navigate", path: "/inbox" },
      { type: "command", command: "open-preferences" },
      { type: "auth-signed-out" },
    ]

    const electronSeen: Array<HostEvent> = []
    const electronStop = electronBridge.subscribe((event) =>
      electronSeen.push(event)
    )
    for (const event of events) {
      for (const handler of electron.listeners.get(desktopChannels.hostEvent) ??
        []) {
        handler({}, event)
      }
    }
    electronStop()

    const tauri = loadTauriBridge()
    const tauriSeen: Array<HostEvent> = []
    const tauriStop = tauri.bridge!.subscribe((event) => tauriSeen.push(event))
    const secondSeen: Array<HostEvent> = []
    tauri.bridge!.subscribe((event) => secondSeen.push(event))
    const listen = tauri.calls.filter(
      (call) => call.command === "plugin:event|listen"
    )
    expect(listen).toHaveLength(1)
    expect(listen[0].args).toMatchObject({
      event: desktopChannels.hostEvent,
      target: { kind: "Any" },
    })
    const handlerId = (listen[0].args as { handler: number }).handler
    const deliver = (payload: HostEvent) =>
      tauri.callbacks.get(handlerId)!({
        event: desktopChannels.hostEvent,
        id: 7,
        payload,
      })
    for (const event of events) deliver(event)

    expect(tauriSeen).toEqual(electronSeen)
    expect(tauriSeen).toEqual(events)
    tauriStop()
    deliver({ type: "auth-ready" })
    expect(tauriSeen).toEqual(events)
    expect(secondSeen.at(-1)).toEqual({ type: "auth-ready" })
    expect(electron.listeners.get(desktopChannels.hostEvent)?.size ?? 0).toBe(0)
  })

  it("installs an immutable bridge only on the trusted origin's main frame", () => {
    const trusted = loadTauriBridge()
    expect(Object.isFrozen(trusted.bridge)).toBe(true)
    expect(() => {
      ;(trusted.context as { forgeDesktop: unknown }).forgeDesktop = {}
    }).toThrow(TypeError)
    expect(trusted.dataset.forgeHost).toBe("macos")

    expect(
      loadTauriBridge({ pageOrigin: "https://evil.test" }).bridge
    ).toBeUndefined()
    expect(
      loadTauriBridge({ pageOrigin: "https://forge.example.evil.test" }).bridge
    ).toBeUndefined()
    expect(loadTauriBridge({ subframe: true }).bridge).toBeUndefined()
    expect(loadTauriBridge({ withInternals: false }).bridge).toBeUndefined()
  })

  it("marks the macOS host once the document is ready", () => {
    const loading = loadTauriBridge({ readyState: "loading" })
    expect(loading.dataset.forgeHost).toBeUndefined()
    for (const handler of loading.domReady) handler()
    expect(loading.dataset.forgeHost).toBe("macos")
  })
})
