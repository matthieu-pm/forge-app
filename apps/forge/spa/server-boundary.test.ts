import { describe, expect, it } from "vitest"
import { serverOnlyModule } from "./server-boundary"

const app = "/repo/apps/forge"
const modules = "/repo/node_modules/.bun/x/node_modules"

describe("SPA server boundary", () => {
  it.each([
    `${modules}/@tanstack/react-start/dist/esm/index.js`,
    `${modules}/@tanstack/start-server-core/dist/esm/index.js`,
    `${modules}/nitro/dist/runtime/index.mjs`,
    `${modules}/workflow/dist/index.js`,
    `${modules}/drizzle-orm/index.js`,
    `${modules}/pg/lib/index.js`,
    `${modules}/@aws-sdk/client-s3/dist-es/index.js`,
    `${modules}/@vercel/blob/dist/index.js`,
    `${app}/src/start.ts`,
    `${app}/src/router.tsx`,
    `${app}/src/routeTree.gen.ts`,
    `${app}/src/routes/api/auth/$.ts`,
    `${app}/src/lib/team-state.start.ts`,
    `${app}/src/lib/server-transport/start-functions.ts`,
    `${app}/src/application/teams/teams.server.ts?v=1`,
    `${app}/src/db/index.ts`,
  ])("rejects %s", (id) => {
    expect(serverOnlyModule(id)).toBeDefined()
  })

  it.each([
    `${modules}/@tanstack/react-router/dist/esm/index.js`,
    `${modules}/@vercel/blob/dist/client.js`,
    `${modules}/better-auth/dist/client/react/index.mjs`,
    `${app}/src/lib/team-state.ts`,
    `${app}/src/lib/product-state-server.ts`,
    `${app}/src/routes/settings.api.tsx`,
    `${app}/spa/routeTree.gen.ts`,
  ])("allows %s", (id) => {
    expect(serverOnlyModule(id)).toBeUndefined()
  })
})
