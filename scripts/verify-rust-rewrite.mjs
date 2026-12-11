import { spawnSync } from "node:child_process"

// A milestone gate, deliberately separate from the ordinary developer commands.
// Continue after a failed command to collect the whole milestone's diagnostics.
const checks = [
  ["node", ["scripts/rust-rewrite-inventory.mjs", "--check"]],
  ["bun", ["scripts/export-rust-reference.mjs", "--check"]],
  ["bun", ["scripts/export-rust-capabilities.mjs", "--check"]],
  ["bun", ["scripts/export-rust-email-templates.mjs", "--check"]],
  ["bun", ["scripts/export-rust-openapi.mjs", "--check"]],
  ["bun", ["scripts/export-rust-preferences.mjs", "--check"]],
  ["bun", ["scripts/rust-framework-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-subagent-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-context-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-web-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-session-budget-reference.mjs", "--check"]],
  ["node", ["scripts/rust-input-reference.mjs", "--check"]],
  ["node", ["scripts/rust-pending-input-reference.mjs", "--check"]],
  ["node", ["scripts/rust-input-delivery-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-search-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-invitation-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-workflow-health-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-operations-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-template-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-template-application-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-loop-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-calls-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-call-provider-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-call-sync-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-money-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-state-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-management-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-provider-contract-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-provider-orders-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-checkout-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-provider-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-plan-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-renewal-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-webhook-reference.mjs", "--check"]],
  ["bun", ["scripts/rust-billing-misc-reference.mjs", "--check"]],
  ["cargo", ["fmt", "--all", "--", "--check"]],
  ["cargo", ["clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"]],
  ["python3", ["scripts/test-rust-postgres.py"]],
  ["python3", ["scripts/test-reference-postgres.py"]],
  ["bun", ["run", "typecheck", "--force"]],
  // The standalone SPA build fails if a server-only module enters its graph.
  ["bun", ["run", "--cwd", "apps/forge", "build:spa"]],
]

let failed = false
for (const [command, args] of checks) {
  console.log(`\nRunning ${command} ${args.join(" ")}\n`)
  const result = spawnSync(command, args, { stdio: "inherit" })
  if (result.error || result.status !== 0) {
    failed = true
    console.error(result.error?.message ?? `${command} exited with ${result.status}`)
  }
}
process.exitCode = failed ? 1 : 0
