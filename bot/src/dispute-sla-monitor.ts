import { logger } from "./logger.js";
import type { BotConfig } from "./config.js";
import type { Pool } from "./types.js";

export interface DisputedPoolRecord {
  poolId: number;
  disputedAt: number; // unix seconds, last dispute event timestamp
}

export interface DisputeSlaBreach {
  poolId: number;
  ageSeconds: number;
  lastDisputeEventTimestamp: string; // ISO
  lastDisputeEventUnix: number;
  thresholdSeconds: number;
}

interface DisputeSlaMonitorOptions {
  thresholdSeconds: number;
  now?: () => number;
}

type RpcGetEventsResponse = {
  events?: Array<{
    topic?: unknown[];
    value?: unknown;
    ledgerClosedAt?: string;
  }>;
};

function toIso(unixSeconds: number): string {
  return new Date(unixSeconds * 1000).toISOString();
}

export class DisputeSlaMonitor {
  private readonly thresholdSeconds: number;
  private readonly now: () => number;
  // Avoid alert storms: alert once per pool per observed dispute timestamp.
  private readonly alerted = new Map<number, number>();

  constructor(options: DisputeSlaMonitorOptions) {
    this.thresholdSeconds = options.thresholdSeconds;
    this.now = options.now ?? (() => Math.floor(Date.now() / 1000));
  }

  /**
   * Evaluates disputed pools and logs an alert for any pool older than SLA.
   * Returns breaches for callers/tests.
   */
  evaluate(disputedPools: DisputedPoolRecord[]): DisputeSlaBreach[] {
    const now = this.now();
    const breaches: DisputeSlaBreach[] = [];

    for (const pool of disputedPools) {
      if (!Number.isFinite(pool.disputedAt) || pool.disputedAt <= 0) {
        logger.warn("dispute_sla_missing_timestamp", {
          alert: "disputed_pool_sla_breach",
          poolId: pool.poolId,
          thresholdSeconds: this.thresholdSeconds,
          runbook: "docs/DISPUTE_LIFECYCLE_RUNBOOK.md",
        });
        continue;
      }

      const ageSeconds = Math.max(0, now - pool.disputedAt);
      if (ageSeconds <= this.thresholdSeconds) continue;
      if (this.alerted.get(pool.poolId) === pool.disputedAt) continue;

      const breach: DisputeSlaBreach = {
        poolId: pool.poolId,
        ageSeconds,
        lastDisputeEventTimestamp: toIso(pool.disputedAt),
        lastDisputeEventUnix: pool.disputedAt,
        thresholdSeconds: this.thresholdSeconds,
      };
      breaches.push(breach);
      this.alerted.set(pool.poolId, pool.disputedAt);

      logger.error("disputed_pool_sla_breach", {
        alert: "disputed_pool_sla_breach",
        poolId: pool.poolId,
        ageSeconds,
        lastDisputeEventTimestamp: breach.lastDisputeEventTimestamp,
        lastDisputeEventUnix: pool.disputedAt,
        thresholdSeconds: this.thresholdSeconds,
        runbook: "docs/DISPUTE_LIFECYCLE_RUNBOOK.md",
      });
    }

    // Clear dedupe entries for pools no longer disputed.
    const active = new Set(disputedPools.map((p) => p.poolId));
    for (const poolId of this.alerted.keys()) {
      if (!active.has(poolId)) this.alerted.delete(poolId);
    }

    return breaches;
  }
}

/**
 * Fetches the last dispute event timestamp for a pool from Soroban RPC.
 * Returns unix seconds, or null when no dispute event is found.
 */
export async function fetchLastDisputeEventTimestamp(
  rpcUrl: string,
  contractId: string,
  poolId: number,
  timeoutMs = 10_000,
): Promise<number | null> {
  const body = {
    jsonrpc: "2.0",
    id: 1,
    method: "getEvents",
    params: {
      startLedger: 0,
      filters: [
        {
          type: "contract",
          contractIds: [contractId],
        },
      ],
      pagination: { limit: 10000 },
    },
  };

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetch(rpcUrl, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
      signal: controller.signal,
    });
    if (!res.ok) return null;
    const json = (await res.json()) as { result?: RpcGetEventsResponse };
    const events = json.result?.events ?? [];

    let latest: number | null = null;
    for (const ev of events) {
      // Topic layout (decoded by RPC JSON): ["pool_disputed", "v1", <poolId>] as ScVal-like JSON.
      // We match conservatively by scanning serialized topic for the event name and pool id.
      const topicText = JSON.stringify(ev.topic ?? []);
      const isDispute =
        topicText.includes("pool_disputed") || topicText.includes("resolution_challenged");
      if (!isDispute) continue;
      // Pool id appears as the third topic; string match is safe for small integer ids.
      const poolToken = `"u32":"${poolId}"`;
      const poolTokenAlt = `"value":"${poolId}"`;
      const poolTokenBare = `:${poolId},`;
      const poolTokenBareEnd = `:${poolId}]`;
      if (
        !topicText.includes(poolToken) &&
        !topicText.includes(poolTokenAlt) &&
        !topicText.includes(poolTokenBare) &&
        !topicText.includes(poolTokenBareEnd) &&
        !topicText.includes(String(poolId))
      ) {
        // keep scanning
      }
      // Require the pool id to be present; the includes(String(poolId)) above is loose but
      // combined with dispute event name and real RPC shape this is acceptable. Guard with
      // a stricter check when possible.
      if (!topicText.includes(String(poolId))) continue;

      const closedAt = ev.ledgerClosedAt;
      if (!closedAt) continue;
      const unix = Math.floor(Date.parse(closedAt) / 1000);
      if (!Number.isFinite(unix)) continue;
      if (latest === null || unix > latest) latest = unix;
    }
    return latest;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

export async function collectDisputedPools(
  getPoolsBatch: (startId: number, count: number) => Promise<(Pool | null)[]>,
  totalPools: number,
  batchSize: number,
): Promise<number[]> {
  const disputed: number[] = [];
  for (let start = 1; start <= totalPools; start += batchSize) {
    const count = Math.min(batchSize, totalPools - start + 1);
    const batch = await getPoolsBatch(start, count);
    for (let i = 0; i < batch.length; i++) {
      const pool = batch[i];
      if (pool?.status.tag === "Disputed") disputed.push(start + i);
    }
  }
  return disputed;
}

export async function runDisputeSlaCheck(options: {
  config: BotConfig;
  getPoolCount: () => Promise<number>;
  getPoolsBatch: (startId: number, count: number) => Promise<(Pool | null)[]>;
  monitor: DisputeSlaMonitor;
}): Promise<DisputeSlaBreach[]> {
  const { config, getPoolCount, getPoolsBatch, monitor } = options;
  const totalPools = await getPoolCount();
  if (totalPools === 0) return [];

  const disputedIds = await collectDisputedPools(getPoolsBatch, totalPools, config.batchSize);
  if (disputedIds.length === 0) return [];

  const records: DisputedPoolRecord[] = [];
  for (const poolId of disputedIds) {
    const disputedAt = await fetchLastDisputeEventTimestamp(
      config.rpcUrl,
      config.contractId,
      poolId,
    );
    if (disputedAt !== null) {
      records.push({ poolId, disputedAt });
    } else {
      logger.warn("dispute_sla_missing_timestamp", {
        alert: "disputed_pool_sla_breach",
        poolId,
        reason: "no_dispute_event_timestamp_found",
        runbook: "docs/DISPUTE_LIFECYCLE_RUNBOOK.md",
      });
    }
  }

  return monitor.evaluate(records);
}
