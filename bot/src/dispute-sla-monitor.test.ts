import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { DisputeSlaMonitor, collectDisputedPools } from "./dispute-sla-monitor.js";

describe("DisputeSlaMonitor", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it("alerts when a disputed pool exceeds SLA and includes context", () => {
    const errorSpy = vi.spyOn(process.stderr, "write").mockImplementation(() => true as any);
    const monitor = new DisputeSlaMonitor({ thresholdSeconds: 3600, now: () => 10_000 });
    const breaches = monitor.evaluate([{ poolId: 7, disputedAt: 6_000 }]); // age 4000
    expect(breaches).toHaveLength(1);
    expect(breaches[0]).toMatchObject({
      poolId: 7,
      ageSeconds: 4000,
      lastDisputeEventUnix: 6000,
      thresholdSeconds: 3600,
    });
    expect(breaches[0].lastDisputeEventTimestamp).toContain("1970-01-01");
    const payload = JSON.parse(String(errorSpy.mock.calls[0][0]));
    expect(payload.msg).toBe("disputed_pool_sla_breach");
    expect(payload.poolId).toBe(7);
    expect(payload.ageSeconds).toBe(4000);
    expect(payload.lastDisputeEventUnix).toBe(6000);
  });

  it("does not alert when under SLA", () => {
    const errorSpy = vi.spyOn(process.stderr, "write").mockImplementation(() => true as any);
    const monitor = new DisputeSlaMonitor({ thresholdSeconds: 3600, now: () => 10_000 });
    const breaches = monitor.evaluate([{ poolId: 1, disputedAt: 9_000 }]); // age 1000
    expect(breaches).toHaveLength(0);
    expect(errorSpy).not.toHaveBeenCalled();
  });

    it("dedupes repeated alerts for same pool/timestamp", () => {
    const errorSpy = vi.spyOn(process.stderr, "write").mockImplementation(() => true as any);
    const monitor = new DisputeSlaMonitor({ thresholdSeconds: 10, now: () => 100 });
    monitor.evaluate([{ poolId: 2, disputedAt: 50 }]);
    monitor.evaluate([{ poolId: 2, disputedAt: 50 }]);
    const breachLogs = errorSpy.mock.calls
      .map((c) => JSON.parse(String(c[0])))
      .filter((p) => p.msg === "disputed_pool_sla_breach");
    expect(breachLogs).toHaveLength(1);
  });

  it("warns when timestamp is missing", () => {
    const warnSpy = vi.spyOn(process.stderr, "write").mockImplementation(() => true as any);
    const monitor = new DisputeSlaMonitor({ thresholdSeconds: 10, now: () => 100 });
    monitor.evaluate([{ poolId: 3, disputedAt: 0 }]);
    const payload = JSON.parse(String(warnSpy.mock.calls[0][0]));
    expect(payload.msg).toBe("dispute_sla_missing_timestamp");
    expect(payload.poolId).toBe(3);
  });
});

describe("collectDisputedPools", () => {
  it("returns only disputed pool ids across batches", async () => {
    const pools = [
      { status: { tag: "Open" } },
      { status: { tag: "Disputed" } },
      { status: { tag: "Settled", values: [0] } },
      { status: { tag: "Disputed" } },
    ] as any;
    const getPoolsBatch = vi.fn(async (startId: number, count: number) =>
      pools.slice(startId - 1, startId - 1 + count),
    );
    const ids = await collectDisputedPools(getPoolsBatch as any, 4, 2);
    expect(ids).toEqual([2, 4]);
  });
});
