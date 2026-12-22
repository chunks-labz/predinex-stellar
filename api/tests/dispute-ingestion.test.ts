/**
 * #1866 — Backend tests: dispute event ingestion idempotency and API shape.
 *
 * Covers:
 *  - Ingesting a dispute event stores it in the pool's history.
 *  - Replaying the same event (same eventId) is a no-op; history stays at one entry.
 *  - A distinct eventId for the same pool appends a second entry.
 *  - Resolve events store the resolvedAt timestamp and flip the summary status.
 *  - Pool detail summary includes the documented dispute fields.
 *  - getSummary returns null fields when a pool has no dispute history.
 *  - isDisputed returns false when a pool has never been disputed.
 *  - isDisputed returns false once a dispute has been resolved.
 *  - Effective status tracks the chronologically latest event when both types exist.
 *  - Interleaved events across multiple pools do not cross-contaminate.
 */

import { beforeEach, describe, expect, it } from 'vitest';
import { DisputeStore } from '../src/services/dispute-store.js';
import type { DisputeEvent } from '../src/services/dispute-store.js';

// ─── Fixtures ────────────────────────────────────────────────────────────────

const BASE_TS = 1_700_000_000; // arbitrary epoch seconds

function disputeEvent(overrides: Partial<DisputeEvent> = {}): DisputeEvent {
  return {
    eventId: 'evt-dispute-001',
    poolId: 42,
    status: 'disputed',
    actor: 'GABC1234ABCD5678EFGH9012IJKL3456MNOP7890QRST1234UVWX5678YZAB',
    disputedAt: BASE_TS,
    ...overrides,
  };
}

function resolveEvent(overrides: Partial<DisputeEvent> = {}): DisputeEvent {
  return {
    eventId: 'evt-resolve-001',
    poolId: 42,
    status: 'resolved',
    actor: 'GADMIN2345EFGH6789IJKL0123MNOP4567QRST8901UVWX2345YZAB6789CD',
    disputedAt: BASE_TS,
    resolvedAt: BASE_TS + 86_400, // 1 day later
    ...overrides,
  };
}

// ─── Ingestion ────────────────────────────────────────────────────────────────

describe('DisputeStore — ingestion', () => {
  let store: DisputeStore;

  beforeEach(() => {
    store = new DisputeStore();
  });

  it('stores a dispute event and returns true', () => {
    const stored = store.ingest(disputeEvent());
    expect(stored).toBe(true);
  });

  it('increments the store size after a successful ingest', () => {
    store.ingest(disputeEvent());
    expect(store.size).toBe(1);
  });

  it('records the event in the pool history', () => {
    store.ingest(disputeEvent());
    const summary = store.getSummary(42);
    expect(summary.disputeHistory).toHaveLength(1);
    expect(summary.disputeHistory[0].eventId).toBe('evt-dispute-001');
    expect(summary.disputeHistory[0].poolId).toBe(42);
    expect(summary.disputeHistory[0].status).toBe('disputed');
  });
});

// ─── Idempotency ─────────────────────────────────────────────────────────────

describe('DisputeStore — idempotency', () => {
  let store: DisputeStore;

  beforeEach(() => {
    store = new DisputeStore();
  });

  it('replaying the same eventId is a no-op and returns false', () => {
    const event = disputeEvent();
    store.ingest(event);
    const second = store.ingest(event);
    expect(second).toBe(false);
  });

  it('does not duplicate the history entry on replay', () => {
    const event = disputeEvent();
    store.ingest(event);
    store.ingest(event);
    expect(store.getSummary(42).disputeHistory).toHaveLength(1);
  });

  it('does not change the store size on replay', () => {
    const event = disputeEvent();
    store.ingest(event);
    store.ingest(event);
    store.ingest(event);
    expect(store.size).toBe(1);
  });

  it('allows a different eventId for the same pool to be stored', () => {
    store.ingest(disputeEvent({ eventId: 'evt-dispute-001' }));
    const second = store.ingest(disputeEvent({ eventId: 'evt-dispute-002' }));
    expect(second).toBe(true);
    expect(store.getSummary(42).disputeHistory).toHaveLength(2);
  });

  it('replaying one of multiple events only discards that duplicate', () => {
    store.ingest(disputeEvent({ eventId: 'evt-dispute-001' }));
    store.ingest(disputeEvent({ eventId: 'evt-dispute-002' }));
    // replay first
    store.ingest(disputeEvent({ eventId: 'evt-dispute-001' }));

    expect(store.size).toBe(2);
    expect(store.getSummary(42).disputeHistory).toHaveLength(2);
  });
});

// ─── Resolve events ───────────────────────────────────────────────────────────

describe('DisputeStore — resolve events', () => {
  let store: DisputeStore;

  beforeEach(() => {
    store = new DisputeStore();
  });

  it('stores a resolve event and sets disputeResolvedAt', () => {
    store.ingest(resolveEvent());
    const summary = store.getSummary(42);
    expect(summary.disputeResolvedAt).toBe(
      new Date((BASE_TS + 86_400) * 1000).toISOString()
    );
  });

  it('status is resolved after a resolve event without a prior dispute event', () => {
    store.ingest(resolveEvent());
    expect(store.getSummary(42).disputeStatus).toBe('resolved');
  });

  it('status becomes resolved when resolve event follows dispute event', () => {
    store.ingest(disputeEvent());
    store.ingest(resolveEvent());
    expect(store.getSummary(42).disputeStatus).toBe('resolved');
  });

  it('isDisputed returns false after resolution', () => {
    store.ingest(disputeEvent());
    store.ingest(resolveEvent());
    expect(store.isDisputed(42)).toBe(false);
  });
});

// ─── API shape (PoolDisputeSummary) ───────────────────────────────────────────

describe('DisputeStore — pool detail API shape (#1866)', () => {
  let store: DisputeStore;

  beforeEach(() => {
    store = new DisputeStore();
  });

  it('returns null fields when a pool has never been disputed', () => {
    const summary = store.getSummary(99);
    expect(summary.disputeStatus).toBeNull();
    expect(summary.disputeOpenedAt).toBeNull();
    expect(summary.disputeResolvedAt).toBeNull();
    expect(summary.disputeHistory).toHaveLength(0);
  });

  it('returns documented fields after a dispute event', () => {
    store.ingest(disputeEvent());
    const summary = store.getSummary(42);

    // All documented API fields must be present.
    expect(summary).toMatchObject({
      disputeStatus: 'disputed',
      disputeOpenedAt: expect.any(String),
      disputeResolvedAt: null,
      disputeHistory: expect.any(Array),
    });
    // The ISO timestamp must be parseable.
    expect(() => new Date(summary.disputeOpenedAt!)).not.toThrow();
    expect(Number.isFinite(new Date(summary.disputeOpenedAt!).getTime())).toBe(true);
  });

  it('returns documented fields after open+resolve sequence', () => {
    store.ingest(disputeEvent());
    store.ingest(resolveEvent());
    const summary = store.getSummary(42);

    expect(summary).toMatchObject({
      disputeStatus: 'resolved',
      disputeOpenedAt: expect.any(String),
      disputeResolvedAt: expect.any(String),
      disputeHistory: expect.arrayContaining([
        expect.objectContaining({ status: 'disputed' }),
        expect.objectContaining({ status: 'resolved' }),
      ]),
    });
  });

  it('history is ordered oldest-first', () => {
    store.ingest(disputeEvent({ eventId: 'evt-a', disputedAt: BASE_TS }));
    store.ingest(disputeEvent({ eventId: 'evt-b', disputedAt: BASE_TS + 100 }));
    const { disputeHistory } = store.getSummary(42);

    expect(disputeHistory[0].eventId).toBe('evt-a');
    expect(disputeHistory[1].eventId).toBe('evt-b');
  });

  it('disputeOpenedAt reflects the most recent dispute-open event', () => {
    // Two open events before a resolve — the later open should be surfaced.
    store.ingest(disputeEvent({ eventId: 'evt-open-1', disputedAt: BASE_TS }));
    store.ingest(resolveEvent({ eventId: 'evt-resolve-1', disputedAt: BASE_TS, resolvedAt: BASE_TS + 1000 }));
    store.ingest(disputeEvent({ eventId: 'evt-open-2', disputedAt: BASE_TS + 2000 }));

    const summary = store.getSummary(42);
    expect(summary.disputeStatus).toBe('disputed');
    expect(summary.disputeOpenedAt).toBe(new Date((BASE_TS + 2000) * 1000).toISOString());
  });

  it('isDisputed returns false for a pool with no history', () => {
    expect(store.isDisputed(100)).toBe(false);
  });

  it('isDisputed returns true for a pool with an open dispute', () => {
    store.ingest(disputeEvent());
    expect(store.isDisputed(42)).toBe(true);
  });
});

// ─── Multi-pool isolation ─────────────────────────────────────────────────────

describe('DisputeStore — multi-pool isolation', () => {
  let store: DisputeStore;

  beforeEach(() => {
    store = new DisputeStore();
  });

  it('events for different pools do not share history', () => {
    store.ingest(disputeEvent({ eventId: 'evt-pool-1', poolId: 1 }));
    store.ingest(disputeEvent({ eventId: 'evt-pool-2', poolId: 2 }));

    expect(store.getSummary(1).disputeHistory).toHaveLength(1);
    expect(store.getSummary(2).disputeHistory).toHaveLength(1);
    expect(store.getSummary(3).disputeHistory).toHaveLength(0);
  });

  it('resolving one pool does not affect another', () => {
    store.ingest(disputeEvent({ eventId: 'evt-open-1', poolId: 1 }));
    store.ingest(disputeEvent({ eventId: 'evt-open-2', poolId: 2 }));
    store.ingest(resolveEvent({ eventId: 'evt-resolve-2', poolId: 2 }));

    expect(store.isDisputed(1)).toBe(true);
    expect(store.isDisputed(2)).toBe(false);
  });
});
