// Loaded with `bun --preload` for local acceptance only. The release scripts'
// environment validation refuses loopback origins, which is right for a real
// release and unavoidable here, so this run replaces that one module and logs
// it. The release scripts themselves run unmodified.
import { plugin } from "bun"

plugin({
  name: "forge-acceptance-release-environment",
  setup(build) {
    build.onLoad({ filter: /scripts\/lib\/script-environment\.ts$/ }, () => ({
      loader: "ts",
      contents:
        "export function validateReleaseEnvironment(operation: string) { console.error(`[acceptance] skipped release environment validation (${operation}); origins are loopback.`) }",
    }))
  },
})
