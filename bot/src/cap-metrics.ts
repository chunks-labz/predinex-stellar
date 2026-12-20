/**
 * Stake-cap utilisation metrics for the settlement bot.
 *
 * Tracks per-pool cap utilisation (how full each capped pool is) and
 * blocked bet attempts (bets rejected with ExposureLimitExceeded).
 *
 * Metrics are exposed via the /metrics endpoint in Prometheus text format
 * alongside the existing RPC metrics rendered by rpc-metrics.ts.
 *
 * Usage
 * ─────
 * Call recordCapUtilisation() during each poll cycle after fetching pool state.
 * Call recordBlockedCapAttempt() when a contract call fails with error code 80
 * (ExposureLimitExceeded).
 *
 * Rendered metric names
 * ─────────────────────
 *   predinex_pool_cap_utilisation_ratio      gauge   [0, 1]  per pool_id
 *   predinex_pool_cap_total_staked           gauge   stroops per pool_id
 *   predinex_pool_cap_limit                  gauge   stroops per pool_id (0 = uncapped)
 *   predinex_pool_cap_blocked_attempts_total counter          per pool_id
 */

/** Snapshot of cap utilisation for a single pool recorded in one poll cycle. */
export interface CapUtilisationEntry {
  poolId: number;
  /** Cap in raw token units (stroops). 0 means uncapped. */
  cap: bigint;
  /** Total staked by all participants across both outcomes. */
  totalStaked: bigint;
}

// ── In-process store ─────────────────────────────────────────────────────────

/** Latest utilisation snapshot per pool. Overwritten each poll cycle. */
const utilisationByPool = new Map<number, CapUtilisationEntry>();

/** Cumulative blocked-bet counter per pool. */
const blockedAttemptsByPool = new Map<number, number>();

// ── Write API ────────────────────────────────────────────────────────────────

/**
 * Update the latest cap-utilisation snapshot for a pool.
 *
 * Call this for every pool with a non-zero cap after fetching pool state
 * during a poll cycle.  Uncapped pools (cap === 0n) may also be recorded
 * so the gauge stays populated; the ratio will be 0 for them.
 */
export function recordCapUtilisation(entry: CapUtilisationEntry): void {
  utilisationByPool.set(entry.poolId, entry);
}

/**
 * Increment the blocked-attempt counter for a pool.
 *
 * Call this when a `place_bet` or `place_bet_multi_asset` call fails with
 * ContractError code 80 (ExposureLimitExceeded).
 */
export function recordBlockedCapAttempt(poolId: number): void {
  blockedAttemptsByPool.set(poolId, (blockedAttemptsByPool.get(poolId) ?? 0) + 1);
}

// ── Read API ─────────────────────────────────────────────────────────────────

/** Return all current utilisation snapshots (sorted by pool id for stability). */
export function getCapUtilisationEntries(): CapUtilisationEntry[] {
  return [...utilisationByPool.values()].sort((a, b) => a.poolId - b.poolId);
}

/** Return blocked-attempt totals keyed by pool id. */
export function getBlockedAttemptCounts(): Map<number, number> {
  return new Map(blockedAttemptsByPool);
}

// ── Prometheus renderer ───────────────────────────────────────────────────────

/**
 * Render stake-cap metrics in Prometheus text exposition format.
 *
 * Append this output to the existing /metrics response so cap utilisation
 * appears in the same scrape target as RPC metrics.
 */
export function renderCapMetrics(): string {
  const lines: string[] = [
    "# HELP predinex_pool_cap_utilisation_ratio Fraction of the per-pool stake cap used (0–1). 0 for uncapped pools.",
    "# TYPE predinex_pool_cap_utilisation_ratio gauge",
  ];

  const entries = getCapUtilisationEntries();

  for (const { poolId, cap, totalStaked } of entries) {
    const ratio =
      cap > 0n
        ? Math.min(1, Number(totalStaked) / Number(cap))
        : 0;
    lines.push(
      `predinex_pool_cap_utilisation_ratio{pool_id="${poolId}"} ${ratio.toFixed(6)}`,
    );
  }

  lines.push(
    "",
    "# HELP predinex_pool_cap_total_staked Total tokens staked in the pool across all participants (stroops).",
    "# TYPE predinex_pool_cap_total_staked gauge",
  );
  for (const { poolId, totalStaked } of entries) {
    lines.push(
      `predinex_pool_cap_total_staked{pool_id="${poolId}"} ${totalStaked.toString()}`,
    );
  }

  lines.push(
    "",
    "# HELP predinex_pool_cap_limit Configured per-user position cap for the pool (stroops). 0 = uncapped.",
    "# TYPE predinex_pool_cap_limit gauge",
  );
  for (const { poolId, cap } of entries) {
    lines.push(
      `predinex_pool_cap_limit{pool_id="${poolId}"} ${cap.toString()}`,
    );
  }

  lines.push(
    "",
    "# HELP predinex_pool_cap_blocked_attempts_total Cumulative bets rejected because they would exceed the pool's stake cap.",
    "# TYPE predinex_pool_cap_blocked_attempts_total counter",
  );
  for (const [poolId, count] of [...blockedAttemptsByPool].sort(([a], [b]) => a - b)) {
    lines.push(
      `predinex_pool_cap_blocked_attempts_total{pool_id="${poolId}"} ${count}`,
    );
  }

  return `${lines.join("\n")}\n`;
}

// ── Test helpers ─────────────────────────────────────────────────────────────

/** Reset all in-process state; intended for isolated unit tests. */
export function resetCapMetrics(): void {
  utilisationByPool.clear();
  blockedAttemptsByPool.clear();
}
