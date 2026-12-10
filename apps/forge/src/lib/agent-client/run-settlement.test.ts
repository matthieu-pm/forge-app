import { describe, expect, it } from "vitest"

import {
  latestRunEventType,
  nextRunSettlement,
  runDeliverySettled,
} from "@/lib/agent-client/run-settlement"

const runId = "00000000-0000-4000-8000-000000000002"
const otherRunId = "00000000-0000-4000-8000-000000000003"

function at(
  sequence: number,
  type: Parameters<typeof nextRunSettlement>[1],
  run = runId
) {
  return { runId: run, sequence, type }
}

describe("run delivery settlement", () => {
  it("settles a delivery on its own waiting or terminal event", () => {
    expect(
      runDeliverySettled(
        [at(1, "run.created"), at(2, "run.started"), at(3, "run.completed")],
        runId
      )
    ).toBe(true)
    expect(
      runDeliverySettled(
        [at(1, "run.created"), at(2, "approval.requested")],
        runId
      )
    ).toBe(true)
  })

  it("does not let an older waiting event settle a resumed approval delivery", () => {
    const events = [
      at(1, "run.created"),
      at(2, "approval.requested"),
      at(3, "run.waiting"),
      at(4, "approval.resolved"),
      at(5, "assistant.delta"),
    ]
    expect(runDeliverySettled(events, runId)).toBe(false)
  })

  it("does not let an older completion settle a later handoff delivery", () => {
    const events = [
      at(1, "run.created"),
      at(2, "run.completed"),
      at(3, "run.started"),
      at(4, "tool.started"),
    ]
    expect(runDeliverySettled(events, runId)).toBe(false)
    expect(runDeliverySettled([...events, at(5, "run.completed")], runId)).toBe(
      true
    )
  })

  it("orders by sequence rather than arrival and ignores other runs", () => {
    const events = [
      at(5, "assistant.delta"),
      at(2, "run.waiting"),
      at(4, "approval.resolved"),
      at(9, "run.completed", otherRunId),
      at(1, "run.created"),
    ]
    expect(runDeliverySettled(events, runId)).toBe(false)
    expect(latestRunEventType(events, runId)).toBe("assistant.delta")
  })

  it("keeps a settled delivery settled across trailing neutral events", () => {
    expect(nextRunSettlement(true, "run.usage")).toBe(true)
    expect(nextRunSettlement(false, "run.usage")).toBe(false)
    expect(nextRunSettlement(true, "approval.resolved")).toBe(false)
  })
})
