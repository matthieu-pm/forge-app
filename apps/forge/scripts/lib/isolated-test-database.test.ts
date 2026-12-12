// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { neonConfig } from "@neondatabase/serverless"
import { DATABASE_TARGETS } from "./database-targets"
import {
  assertIsolatedTestConnection,
  isolatedTestTarget,
  verifyIsolatedTestIdentity,
} from "./isolated-test-database"
import {
  assertMigrationTarget,
  runSerializedMigrations,
} from "./serialized-migrations"

const run = "0123456789abcdef"
const database = `forge_local_${run}_commands`
const local = `postgresql://forge_reference_test@127.0.0.1:56593/${database}`
const staging = DATABASE_TARGETS.staging
const stagingUrl = `postgresql://fixture:fixture@${staging.host}/${staging.database}?sslmode=require`
const production = DATABASE_TARGETS.production
const productionUrl = `postgresql://fixture:fixture@${production.host}/${production.database}?sslmode=require`
const original = {
  wsProxy: neonConfig.wsProxy,
  useSecureWebSocket: neonConfig.useSecureWebSocket,
  pipelineTLS: neonConfig.pipelineTLS,
  pipelineConnect: neonConfig.pipelineConnect,
}

function optIn() {
  vi.stubEnv("FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN", run)
  vi.stubEnv("FORGE_DISPOSABLE_LOCAL_NEON_PROXY", "127.0.0.1:56594")
}

describe("disposable local test targets", () => {
  beforeEach(() => {
    vi.stubEnv("FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN", "")
    vi.stubEnv("FORGE_DISPOSABLE_LOCAL_NEON_PROXY", "")
  })
  afterEach(() => {
    vi.unstubAllEnvs()
    Object.assign(neonConfig, original)
  })

  it("accepts a run-scoped loopback database when the runner opted in", () => {
    optIn()
    expect(assertIsolatedTestConnection(local)).toEqual({
      environment: "disposable-local",
      branchId: null,
      host: "127.0.0.1",
      database,
    })
    expect(isolatedTestTarget("document-acceptance", local)).toMatchObject({
      environment: "disposable-local",
      database,
    })
    expect(
      isolatedTestTarget("staging", local.replace("127.0.0.1", "[::1]"))
    ).toMatchObject({ host: "[::1]" })
    expect(neonConfig.useSecureWebSocket).toBe(false)
    const proxy = neonConfig.wsProxy as (host: string, port: number) => string
    expect(proxy("127.0.0.1", 56593)).toBe(
      "127.0.0.1:56594/v1?address=127.0.0.1:56593"
    )
  })

  it("rejects every loopback database without the runner's opt-in", () => {
    expect(() => assertIsolatedTestConnection(local)).toThrow(
      "FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN"
    )
    vi.stubEnv("FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN", "not-a-run-id")
    expect(() => isolatedTestTarget("staging", local)).toThrow(
      "FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN"
    )
    expect(neonConfig.wsProxy).toBe(original.wsProxy)
    expect(() =>
      assertMigrationTarget(local, {
        environment: "disposable-local",
        branchId: null,
        host: "127.0.0.1",
        database,
      })
    ).toThrow("FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN")
  })

  it("rejects databases from another run, other names and a missing proxy", () => {
    optIn()
    for (const name of [
      "forge_local_fedcba9876543210_commands",
      "forge_staging",
      "neondb",
      "postgres",
      `forge_local_${run}_`,
      `forge_local_${run}_Commands`,
    ])
      expect(() =>
        isolatedTestTarget("staging", local.replace(database, name))
      ).toThrow("not created by this test run")
    vi.stubEnv("FORGE_DISPOSABLE_LOCAL_NEON_PROXY", "proxy.example.com:56594")
    expect(() => isolatedTestTarget("staging", local)).toThrow(
      "loopback FORGE_DISPOSABLE_LOCAL_NEON_PROXY"
    )
  })

  it("rejects non-loopback hosts, routing parameters and implicit ports", () => {
    optIn()
    const target = {
      environment: "disposable-local" as const,
      branchId: null,
      host: "127.0.0.1",
      database,
    }
    for (const url of [
      local.replace("127.0.0.1", "localhost"),
      local.replace("127.0.0.1", "10.0.0.5"),
      local.replace("127.0.0.1", "127.0.0.2"),
      local.replace("127.0.0.1", staging.host),
      local.replace(":56593", ""),
      `${local}?host=/tmp`,
      `${local}?sslmode=require`,
      `${local}#fragment`,
      local.replace("postgresql:", "http:"),
    ])
      expect(() => assertMigrationTarget(url, target), url).toThrow()
    for (const host of ["localhost", staging.host, "10.0.0.5"])
      expect(() => assertMigrationTarget(local, { ...target, host })).toThrow(
        "loopback databases"
      )
    expect(() =>
      assertMigrationTarget(local, {
        ...target,
        branchId: staging.branchId as unknown as null,
      })
    ).toThrow("without a Neon branch")
    // A non-loopback URL never becomes a local target: it keeps the staging
    // target and its original rejection.
    expect(() =>
      assertIsolatedTestConnection(local.replace("127.0.0.1", "localhost"))
    ).toThrow("TLS PostgreSQL")
  })

  it("never takes a production release", () => {
    optIn()
    expect(() =>
      assertMigrationTarget(
        local,
        {
          environment: "disposable-local",
          branchId: null,
          host: "127.0.0.1",
          database,
        },
        {
          sourceRevision: "a".repeat(40),
          expectedCurrentCount: 1,
          expectedCurrentHash: "b".repeat(64),
        }
      )
    ).toThrow("production release")
  })

  it("keeps staging and production behavior unchanged, with or without the opt-in", () => {
    for (const opted of [false, true]) {
      if (opted) optIn()
      expect(assertIsolatedTestConnection(stagingUrl)).toEqual({
        environment: "staging",
        ...staging,
      })
      expect(isolatedTestTarget("document-acceptance", stagingUrl)).toEqual({
        environment: "document-acceptance",
        ...DATABASE_TARGETS["document-acceptance"],
      })
      expect(() => assertIsolatedTestConnection(productionUrl)).toThrow(
        "exact expected direct database host"
      )
      expect(() =>
        assertIsolatedTestConnection(stagingUrl.replace("require", "disable"))
      ).toThrow("TLS PostgreSQL")
      expect(() =>
        assertMigrationTarget(productionUrl, {
          environment: "production",
          ...production,
        })
      ).toThrow("source-bound release")
    }
  })

  it("checks the actual database, missing branch and runner marker", async () => {
    optIn()
    const target = assertIsolatedTestConnection(local)
    const reply = (row: Record<string, unknown>) => ({
      query: vi.fn().mockResolvedValue({ rows: [row] }),
    })
    const good = {
      database,
      branch: null,
      address: "127.0.0.1",
      marker: `forge-disposable-local:${run}`,
    }
    await expect(
      verifyIsolatedTestIdentity(reply(good), target)
    ).resolves.toBeUndefined()
    for (const bad of [
      { ...good, database: "forge_staging" },
      { ...good, branch: staging.branchId },
      { ...good, address: "10.0.0.5" },
      { ...good, address: null },
      { ...good, marker: null },
      { ...good, marker: "forge-disposable-local:fedcba9876543210" },
    ])
      await expect(
        verifyIsolatedTestIdentity(reply(bad), target)
      ).rejects.toThrow("disposable local test target")
    // Callers without a target get a local check only for a loopback server.
    await expect(
      verifyIsolatedTestIdentity(reply(good))
    ).resolves.toBeUndefined()
    for (const bad of [
      { ...good, address: "10.0.0.5" },
      { ...good, address: null },
      { ...good, branch: staging.branchId },
    ])
      await expect(verifyIsolatedTestIdentity(reply(bad))).rejects.toThrow(
        "isolated test target"
      )
    await expect(
      verifyIsolatedTestIdentity(
        reply({ ...good, database: "forge_local_fedcba9876543210_commands" })
      )
    ).rejects.toThrow("not created by this test run")
    vi.stubEnv("FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN", "")
    await expect(verifyIsolatedTestIdentity(reply(good))).rejects.toThrow(
      "isolated test target"
    )
    await expect(
      verifyIsolatedTestIdentity(
        reply({ database: staging.database, branch: staging.branchId })
      )
    ).resolves.toBeUndefined()
    const client = { query: vi.fn() }
    await expect(verifyIsolatedTestIdentity(client, target)).rejects.toThrow(
      "FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN"
    )
    await expect(runSerializedMigrations(client, [], target)).rejects.toThrow(
      "FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN"
    )
    expect(client.query).not.toHaveBeenCalled()
  })
})
