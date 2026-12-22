/**
 * Unit tests for bot/src/cap-metrics.ts
 */
import { describe, it, expect, beforeEach } from "vitest";
import {
  recordCapUtilisation,
  recordBlockedCapAttempt,
  getCapUtilisationEntries,
  getBlockedAttemptCounts,
  renderCapMetrics,
  resetCapMetrics,
} from "./cap-metrics.js";

beforeEach(() => {
  resetCapMetrics();
});

describe("recordCapUtilisation / getCapUtilisationEntries", () => {
  it("stores a utilisation entry", () => {
    recordCapUtilisation({ poolId: 1, cap: 1_000_000n, totalStaked: 500_000n });
    const entries = getCapUtilisationEntries();
    expect(entries).toHaveLength(1);
    expect(entries[0]).toMatchObject({ poolId: 1, cap: 1_000_000n, totalStaked: 500_000n });
  });

  it("overwrites the entry for the same pool", () => {
    recordCapUtilisation({ poolId: 1, cap: 1_000_000n, totalStaked: 200_000n });
    recordCapUtilisation({ poolId: 1, cap: 1_000_000n, totalStaked: 800_000n });
    expect(getCapUtilisationEntries()).toHaveLength(1);
    expect(getCapUtilisationEntries()[0].totalStaked).toBe(800_000n);
  });

  it("returns entries sorted by pool id", () => {
    recordCapUtilisation({ poolId: 5, cap: 100n, totalStaked: 50n });
    recordCapUtilisation({ poolId: 2, cap: 100n, totalStaked: 50n });
    recordCapUtilisation({ poolId: 9, cap: 100n, totalStaked: 50n });
    const ids = getCapUtilisationEntries().map((e) => e.poolId);
    expect(ids).toEqual([2, 5, 9]);
  });
});

describe("recordBlockedCapAttempt / getBlockedAttemptCounts", () => {
  it("increments the counter for a pool", () => {
    recordBlockedCapAttempt(7);
    recordBlockedCapAttempt(7);
    recordBlockedCapAttempt(7);
    expect(getBlockedAttemptCounts().get(7)).toBe(3);
  });

  it("tracks separate pools independently", () => {
    recordBlockedCapAttempt(1);
    recordBlockedCapAttempt(2);
    recordBlockedCapAttempt(2);
    const counts = getBlockedAttemptCounts();
    expect(counts.get(1)).toBe(1);
    expect(counts.get(2)).toBe(2);
  });
});

describe("renderCapMetrics", () => {
  it("renders zero metrics gracefully when empty", () => {
    const output = renderCapMetrics();
    expect(output).toContain("# HELP predinex_pool_cap_utilisation_ratio");
    expect(output).toContain("# HELP predinex_pool_cap_blocked_attempts_total");
    // No data lines
    expect(output).not.toMatch(/pool_id="[0-9]+"/);
  });

  it("renders utilisation ratio correctly for a 50% filled pool", () => {
    recordCapUtilisation({ poolId: 3, cap: 1_000_000n, totalStaked: 500_000n });
    const output = renderCapMetrics();
    expect(output).toContain('predinex_pool_cap_utilisation_ratio{pool_id="3"} 0.500000');
    expect(output).toContain('predinex_pool_cap_total_staked{pool_id="3"} 500000');
    expect(output).toContain('predinex_pool_cap_limit{pool_id="3"} 1000000');
  });

  it("clamps utilisation ratio to 1.0 when staked exceeds cap", () => {
    recordCapUtilisation({ poolId: 4, cap: 500n, totalStaked: 600n });
    const output = renderCapMetrics();
    expect(output).toContain('predinex_pool_cap_utilisation_ratio{pool_id="4"} 1.000000');
  });

  it("renders 0 ratio for uncapped pool (cap=0)", () => {
    recordCapUtilisation({ poolId: 5, cap: 0n, totalStaked: 999n });
    const output = renderCapMetrics();
    expect(output).toContain('predinex_pool_cap_utilisation_ratio{pool_id="5"} 0.000000');
  });

  it("renders blocked attempts counter", () => {
    recordBlockedCapAttempt(10);
    recordBlockedCapAttempt(10);
    const output = renderCapMetrics();
    expect(output).toContain('predinex_pool_cap_blocked_attempts_total{pool_id="10"} 2');
  });
});

describe("resetCapMetrics", () => {
  it("clears all state", () => {
    recordCapUtilisation({ poolId: 1, cap: 100n, totalStaked: 50n });
    recordBlockedCapAttempt(1);
    resetCapMetrics();
    expect(getCapUtilisationEntries()).toHaveLength(0);
    expect(getBlockedAttemptCounts().size).toBe(0);
  });
});
