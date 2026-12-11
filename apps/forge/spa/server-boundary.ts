import type { Plugin } from "vite"

/**
 * Modules the browser bundle must never contain: TanStack Start and its server
 * functions, Nitro, workflow, database and provider SDKs, and server-only
 * source. A match fails the SPA build.
 */
export const serverOnlyModules: ReadonlyArray<RegExp> = [
  /\/node_modules\/@tanstack\/(react-)?start[^/]*\//,
  /\/node_modules\/nitro\//,
  /\/node_modules\/(workflow|@workflow\/[^/]+)\//,
  /\/node_modules\/(drizzle-orm|pg|postgres|@neondatabase\/[^/]+)\//,
  // `@vercel/blob/client` stays allowed: the browser uploads straight to the
  // blob store with the grant Rust issues.
  /\/node_modules\/(@aws-sdk\/[^/]+|resend|@polar-sh\/sdk|undici)\//,
  /\/node_modules\/@vercel\/blob\/dist\/index\.js$/,
  /\/node_modules\/@orpc\/server\//,
  /\/node_modules\/better-auth\/dist\/(api|db\/adapter|adapters|integrations)\//,
  /\/src\/start\.ts$/,
  /\/src\/router\.tsx$/,
  /\/src\/routeTree\.gen\.ts$/,
  /\/src\/routes\/api\//,
  /\/src\/workflows\//,
  /\/src\/db\//,
  /\.start\.tsx?$/,
  /\.server\.tsx?$/,
  /\/src\/lib\/server-transport\/start-functions\.ts$/,
]

export function serverOnlyModule(id: string) {
  const path = id.split("?")[0]
  return serverOnlyModules.find((pattern) => pattern.test(path))
}

/** Fails the SPA build when any server-only module reaches the bundle. */
export function serverBoundary(): Plugin {
  return {
    name: "forge-spa-server-boundary",
    apply: "build",
    buildEnd() {
      const leaks = [...this.getModuleIds()]
        .map((id) => ({ id, pattern: serverOnlyModule(id) }))
        .filter((leak) => leak.pattern)
      if (leaks.length)
        this.error(
          `The SPA bundle reached server-only modules:\n${leaks
            .map(({ id, pattern }) => `  ${id} (${pattern})`)
            .join("\n")}`
        )
    },
  }
}
