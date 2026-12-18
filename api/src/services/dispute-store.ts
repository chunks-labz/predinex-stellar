/**
 * DisputeStore — in-memory dispute event ingestion (#1866).
 *
 * Provides idempotent ingestion of on-chain dispute events for the pool
 * settlement lifecycle.  Duplicate events (same eventId) are silently
 * discarded so replays from the indexer do not duplicate history entries.
 *
 * Shape of a dispute event:
 *   - eventId    — unique, stable identifier produced by the indexer
 *   - poolId     — numeric pool identifier
 *   - status     — 'disputed' | 'resolved'
 *   - actor      — Stellar address that triggered the transition
 *   - disputedAt — Unix epoch seconds of the on-chain event
 *   - resolvedAt — Unix epoch seconds; present only when status = 'resolved'
 *
 * Shape of a pool detail dispute summary (returned by GET /api/markets/:id):
 *   - disputeStatus       — 'disputed' | 'resolved' | null
 *   - disputeOpenedAt     — ISO 8601 string when dispute opened, or null
 *   - disputeResolvedAt   — ISO 8601 string when resolved, or null
 *   - disputeHistory      — array of DisputeEvent entries, oldest first
 */

export interface DisputeEvent {
  /** Stable de-duplication key; matches the indexer event id. */
  eventId: string;
  poolId: number;
  /** 'disputed' = resolution challenged, 'resolved' = admin/voting closed the dispute. */
  status: 'disputed' | 'resolved';
  /** Stellar address that opened or closed the dispute. */
  actor: string;
  /** Unix epoch seconds of the on-chain event. */
  disputedAt: number;
  /** Unix epoch seconds; only present when status = 'resolved'. */
  resolvedAt?: number;
}

export interface PoolDisputeSummary {
  /** Current dispute status, or null when the pool has never been disputed. */
  disputeStatus: 'disputed' | 'resolved' | null;
  /** ISO 8601 string of the most-recent dispute-open event, or null. */
  disputeOpenedAt: string | null;
  /** ISO 8601 string of the most-recent dispute-resolve event, or null. */
  disputeResolvedAt: string | null;
  /** Full ordered history for the pool, oldest first. */
  disputeHistory: DisputeEvent[];
}

export class DisputeStore {
  /** Seen eventIds — guards against duplicate ingestion. */
  private readonly seen = new Set<string>();
  /** All ingested events keyed by pool id, insertion-ordered. */
  private readonly byPool = new Map<number, DisputeEvent[]>();

  /**
   * Ingest one dispute event.
   *
   * Returns `true` when the event was stored and `false` when it was a
   * duplicate (same eventId) that was discarded without modifying state.
   */
  ingest(event: DisputeEvent): boolean {
    if (this.seen.has(event.eventId)) {
      return false;
    }
    this.seen.add(event.eventId);

    if (!this.byPool.has(event.poolId)) {
      this.byPool.set(event.poolId, []);
    }
    // eslint-disable-next-line @typescript-eslint/no-non-null-assertion
    this.byPool.get(event.poolId)!.push({ ...event });
    return true;
  }

  /**
   * Return the dispute summary for a pool.
   *
   * Fields are derived from the ingested event history so callers can verify
   * individual timestamps without additional queries.
   */
  getSummary(poolId: number): PoolDisputeSummary {
    const history = this.byPool.get(poolId) ?? [];

    const lastDisputed = [...history].reverse().find((e) => e.status === 'disputed');
    const lastResolved = [...history].reverse().find((e) => e.status === 'resolved');

    let disputeStatus: 'disputed' | 'resolved' | null = null;
    if (lastDisputed || lastResolved) {
      // The effective status is the one that happened most recently.
      if (!lastResolved) {
        disputeStatus = 'disputed';
      } else if (!lastDisputed) {
        disputeStatus = 'resolved';
      } else {
        disputeStatus =
          lastDisputed.disputedAt >= lastResolved.resolvedAt!
            ? 'disputed'
            : 'resolved';
      }
    }

    return {
      disputeStatus,
      disputeOpenedAt: lastDisputed
        ? new Date(lastDisputed.disputedAt * 1000).toISOString()
        : null,
      disputeResolvedAt: lastResolved
        ? new Date(lastResolved.resolvedAt! * 1000).toISOString()
        : null,
      disputeHistory: history.map((e) => ({ ...e })),
    };
  }

  /** Convenience: check whether a pool is currently in a disputed state. */
  isDisputed(poolId: number): boolean {
    return this.getSummary(poolId).disputeStatus === 'disputed';
  }

  /** Total number of unique events stored (useful for size-limit checks). */
  get size(): number {
    return this.seen.size;
  }
}
