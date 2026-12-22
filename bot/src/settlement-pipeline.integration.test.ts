/**
 * Cross-service settlement integration spec.
 *
 * Runs a complete settlement cycle through the real poller, oracle HTTP
 * client, executor (dry-run), and webhook notifier. Only the external
 * boundaries are stubbed: contract reads, the oracle endpoint, and the
 * webhook receiver. This verifies the hand-off between the chain-facing,
 * resolution, execution, and notification services in one flow.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createHmac } from "node:crypto";
import { Keypair } from "@stellar/stellar-sdk";
import type { BotConfig } from "./config.js";
import type { Pool } from "./types.js";
import { ContractClient } from "./contract-client.js";
import { Poller } from "./poller.js";
import { resetOracleClientStateForTests } from "./oracle-client.js";

const ORACLE_URL = "https://oracle.example.test";
const WEBHOOK_URL = "https://hooks.example.test/settlements";
const WEBHOOK_SECRET = "integration-webhook-secret";
const ORACLE_SECRET = "integration-oracle-secret";

function makePool(overrides: Partial<Pool> = {}): Pool {
  const now = Math.floor(Date.now() / 1000);
  return {
    creator: "GCREATOR",
    title: "Integration pool",
    description: "Cross-service settlement integration fixture",
    outcome_a_name: "Yes",
    outcome_b_name: "No",
    total_a: BigInt(100),
    total_b: BigInt(200),
    participant_count: 5,
    settled: false,
    winning_outcome: null,
    created_at: BigInt(now - 3600),
    expiry: BigInt(now - 60),
    deposit_deadline: BigInt(now - 60),
    status: { tag: "Open" },
    cumulative_volume: BigInt(300),
    template_id: null,
    ...overrides,
  };
}

beforeEach(() => {
  resetOracleClientStateForTests();
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("cross-service settlement flow", () => {
  it("resolves outcomes, settles eligible pools, and delivers a signed cycle webhook", async () => {
    const keypair = Keypair.random();
    const config: BotConfig = {
      rpcUrl: "https://soroban-testnet.stellar.org",
      networkPassphrase: "Test SDF Network ; September 2015",
      network: "testnet",
      allowHttp: false,
      contractId: "C" + "A".repeat(55),
      botSecretKey: keypair.secret(),
      botPublicKey: keypair.publicKey(),
      pollIntervalMs: 300_000,
      batchSize: 100,
      settleBatchSize: 20,
      dryRun: true,
      autoSettleEnabled: true,
      defaultWinningOutcome: 0,
      oracleUrl: ORACLE_URL,
      oracleSecret: ORACLE_SECRET,
      oracleFallbackToDefault: false,
      oracleRequestsPerSecond: 50,
      oracleRateLimitBurst: 50,
      oracleMaxConcurrency: 5,
      oracleRateLimitMode: "reject",
      oracleRetryMaxAttempts: 1,
      oracleRetryBaseDelayMs: 1,
      oracleRetryMaxDelayMs: 1,
      oracleRequestTimeoutMs: 1_000,
      txPollIntervalMs: 10,
      txPollMaxAttempts: 1,
      maxRetries: 1,
      retryBaseDelayMs: 1,
      webhookUrl: WEBHOOK_URL,
      webhookSecret: WEBHOOK_SECRET,
      webhookTimeoutMs: 1_000,
      logLevel: "error",
    };

    const scanSpy = vi
      .spyOn(ContractClient.prototype, "findExpiredUnsettledPools")
      .mockResolvedValue([
        { poolId: 1, pool: makePool({ title: "Oracle-resolved pool" }) },
        { poolId: 2, pool: makePool({ title: "Deferred pool" }) },
        {
          poolId: 3,
          pool: makePool({ title: "On-chain fallback pool", winning_outcome: 0 }),
        },
      ]);
    vi.spyOn(ContractClient.prototype, "getLastScanCount").mockReturnValue(3);

    const oracleRequests: Array<{ url: string; init?: RequestInit }> = [];
    const webhookRequests: Array<{ url: string; init?: RequestInit }> = [];

    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input.toString();

      if (url.startsWith(`${ORACLE_URL}/resolve/`)) {
        oracleRequests.push({ url, init });
        if (url.endsWith("/1")) {
          return new Response(JSON.stringify({ outcome: 1 }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        if (url.endsWith("/2")) {
          return new Response(JSON.stringify({ outcome: null }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        return new Response(null, { status: 503 });
      }

      if (url === WEBHOOK_URL) {
        webhookRequests.push({ url, init });
        return new Response(null, { status: 200 });
      }

      throw new Error(`Unexpected external request: ${url}`);
    });
    vi.stubGlobal("fetch", fetchMock);

    const poller = new Poller(config);
    const summary = await poller.runCycle();

    expect(scanSpy).toHaveBeenCalledWith(config.batchSize);
    expect(summary).toMatchObject({
      poolsScanned: 3,
      poolsExpiredUnsettled: 3,
      settlementsAttempted: 2,
      settlementsSucceeded: 2,
      settlementsFailed: 0,
    });

    // Resolution service: every candidate is checked against the oracle with auth.
    expect(oracleRequests.map((request) => new URL(request.url).pathname)).toEqual([
      "/resolve/1",
      "/resolve/2",
      "/resolve/3",
    ]);
    for (const request of oracleRequests) {
      expect((request.init?.headers as Record<string, string>)["Authorization"]).toBe(
        `Bearer ${ORACLE_SECRET}`,
      );
    }

    // Notification service: one signed settlement-cycle webhook for the two
    // settled pools; the deferred pool is omitted from settlements.
    expect(webhookRequests).toHaveLength(1);
    const webhookInit = webhookRequests[0].init!;
    const body = String(webhookInit.body);
    const payload = JSON.parse(body);

    expect(payload).toMatchObject({
      event: "settlement_cycle",
      network: "testnet",
      contractId: config.contractId,
      dryRun: true,
      cycleNumber: 1,
      instanceId: config.botPublicKey.slice(0, 10),
      summary: { attempted: 2, succeeded: 2, failed: 0 },
    });
    expect(payload.settlements).toEqual([
      expect.objectContaining({ poolId: 1, winningOutcome: 1, success: true }),
      expect.objectContaining({ poolId: 3, winningOutcome: 0, success: true }),
    ]);

    const expectedSignature = createHmac("sha256", WEBHOOK_SECRET)
      .update(body, "utf8")
      .digest("hex");
    const headers = webhookInit.headers as Record<string, string>;
    expect(headers["X-Predinex-Signature"]).toBe(`sha256=${expectedSignature}`);

    // Poller metrics reflect the cross-service cycle outcome.
    expect(poller.getMetrics()).toMatchObject({
      cycleCount: 1,
      pendingPoolsCount: 1,
      errorCount: 0,
      trackedFailurePools: 0,
    });
    expect(poller.getMetrics().lastSettlementAt).toEqual(expect.any(String));
  });
});
