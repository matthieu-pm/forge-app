import type { AgentEvent } from "@/application/agents/event-contract"

/** Events that leave the run's current delivery waiting for a person or finished. */
export const SETTLING_RUN_EVENTS: ReadonlySet<AgentEvent["type"]> = new Set([
  "approval.requested",
  "run.waiting",
  "run.cancelled",
  "run.failed",
  "run.completed",
])

/**
 * Events that open a later delivery on an existing run: a new turn, a managed
 * handoff activation (`run.started`) or a resolved approval that resumes it.
 */
export const OPENING_RUN_EVENTS: ReadonlySet<AgentEvent["type"]> = new Set([
  "run.created",
  "run.started",
  "approval.resolved",
])

/** Applies one event, in delivery order, to the current delivery's settlement. */
export function nextRunSettlement(
  settled: boolean,
  type: AgentEvent["type"]
): boolean {
  if (SETTLING_RUN_EVENTS.has(type)) return true
  if (OPENING_RUN_EVENTS.has(type)) return false
  return settled
}

/**
 * Whether the latest delivery of `runId` is settled. An older waiting or
 * completion event never settles a delivery that opened after it.
 */
export function runDeliverySettled(
  events: ReadonlyArray<Pick<AgentEvent, "runId" | "sequence" | "type">>,
  runId: string
): boolean {
  return events
    .filter((event) => event.runId === runId)
    .sort((left, right) => left.sequence - right.sequence)
    .reduce((settled, event) => nextRunSettlement(settled, event.type), false)
}

/** The latest event type of `runId` in sequence order. */
export function latestRunEventType(
  events: ReadonlyArray<Pick<AgentEvent, "runId" | "sequence" | "type">>,
  runId: string
): AgentEvent["type"] | undefined {
  let latest: Pick<AgentEvent, "sequence" | "type"> | undefined
  for (const event of events) {
    if (event.runId !== runId) continue
    if (!latest || event.sequence >= latest.sequence) latest = event
  }
  return latest?.type
}
