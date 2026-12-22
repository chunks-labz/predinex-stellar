/**
 * Tests for duplicate settlement job prevention (#1768).
 */
import { describe, it, expect, vi } from "vitest";
import { Keypair } from "@stellar/stellar-sdk";
import type { BotConfig } from "./config.js";
import { Executor, dedupeSettleCandidates } from "./executor.js";

function makeConfig(overrides: Partial<BotConfig> = {}): BotConfig {
  const keypair = Keypair.random();
  return {
    rpcUrl: "https://soroban-testnet.stellar.org",
    networkPassphrase: "Test SDF Network ; September 2015",
    network: "testnet",
    allowHttp: false,
    contractId: "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABSC4",
    botSecretKey: keypair.secret(),
    botPublicKey: keypair.publicKey(),
    pollIntervalMs: 1000,
    batchSize: 100,
    settleBatchSize: 20,
    dryRun: true,
    autoSettleEnabled: true,
    defaultWinningOutcome: 0,
    oracleUrl: null,
    oracleSecret: null,
    oracleFallbackToDefault: false,
    txPollIntervalMs: 100,
    txPollMaxAttempts: 2,
    maxRetries: 3,
    retryBaseDelayMs: 1,
    webhookUrl: null,
    webhookSecret: null,
    webhookTimeoutMs: 1000,
    logLevel: "error",
    ...overrides,
  } as BotConfig;
}

describe("dedupeSettleCandidates", () => {
  it("collapses repeated jobs for the same pool and outcome", () => {
    const { unique, duplicates, conflicting } = dedupeSettleCandidates([
      { poolId: 1, winningOutcome: 0 },
      { poolId: 2, winningOutcome: 1 },
      { poolId: 1, winningOutcome: 0 },
    ]);
    expect(unique).toEqual([
      { poolId: 1, winningOutcome: 0 },
      { poolId: 2, winningOutcome: 1 },
    ]);
    expect(duplicates).toEqual([1]);
    expect(conflicting).toEqual([]);
  });

  it("rejects pools queued with conflicting outcomes", () => {
    const { unique, conflicting } = dedupeSettleCandidates([
      { poolId: 3, winningOutcome: 0 },
      { poolId: 3, winningOutcome: 1 },
      { poolId: 4, winningOutcome: 1 },
    ]);
    expect(unique).toEqual([{ poolId: 4, winningOutcome: 1 }]);
    expect(conflicting).toEqual([3]);
  });
});

describe("Executor duplicate job protection", () => {
  it("settles each pool only once when the candidate list repeats it", async () => {
    const executor = new Executor(makeConfig());
    const results = await executor.settleAll([
      { poolId: 10, winningOutcome: 0 },
      { poolId: 10, winningOutcome: 0 },
      { poolId: 11, winningOutcome: 1 },
    ]);
    expect(results.map((r) => r.poolId)).toEqual([10, 11]);
    expect(results.every((r) => r.success)).toBe(true);
  });

  it("reports conflicting duplicate jobs as failures without submitting", async () => {
    const executor = new Executor(makeConfig());
    const results = await executor.settleAll([
      { poolId: 12, winningOutcome: 0 },
      { poolId: 12, winningOutcome: 1 },
    ]);
    expect(results).toHaveLength(1);
    expect(results[0]).toMatchObject({ poolId: 12, success: false, attemptCount: 0 });
    expect(results[0].error).toMatch(/DuplicateSettlementJob/);
  });

  it("does not submit a second job for a pool already in flight", async () => {
    const executor = new Executor(makeConfig());
    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const settleBatch = vi
      .spyOn(executor as unknown as { settleBatch: (b: unknown[]) => Promise<unknown[]> }, "settleBatch")
      .mockImplementation(async (batch) => {
        await gate;
        return (batch as Array<{ poolId: number; winningOutcome: number }>).map((c) => ({
          poolId: c.poolId,
          winningOutcome: c.winningOutcome,
          dryRun: true,
          success: true,
          attemptCount: 0,
          durationMs: 0,
        }));
      });

    const first = executor.settleAll([{ poolId: 20, winningOutcome: 0 }]);
    expect(executor.getInFlightPoolIdsForTest()).toEqual([20]);

    const second = await executor.settleAll([
      { poolId: 20, winningOutcome: 0 },
      { poolId: 21, winningOutcome: 1 },
    ]);
    expect(second.map((r) => r.poolId)).toEqual([21]);

    release();
    const firstResults = await first;
    expect(firstResults.map((r) => r.poolId)).toEqual([20]);
    expect(settleBatch).toHaveBeenCalledTimes(2);
    expect(executor.getInFlightPoolIdsForTest()).toEqual([]);
  });

  it("releases the in-flight lock when a batch throws", async () => {
    const executor = new Executor(makeConfig());
    await expect(
      executor.settleAll([{ poolId: 30, winningOutcome: -1 }]),
    ).rejects.toThrow(/InvalidOutcome/);
    expect(executor.getInFlightPoolIdsForTest()).toEqual([]);
  });
});
