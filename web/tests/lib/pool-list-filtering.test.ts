import { describe, expect, it } from 'vitest';
import {
  countPoolsByStatus,
  derivePoolStatus,
  filterPools,
  hasActivePoolFilters,
  parsePoolFiltersFromParams,
  poolFiltersToParams,
  DEFAULT_POOL_FILTERS,
  type PoolLike,
  type PoolListFilters,
} from '../../app/lib/pool-list-filtering';
import type { ProcessedMarket } from '../../app/lib/market-types';

function filters(overrides: Partial<PoolListFilters> = {}): PoolListFilters {
  return { ...DEFAULT_POOL_FILTERS, ...overrides };
}

function pool(overrides: Partial<PoolLike>): PoolLike {
  return {
    poolId: 1,
    title: 'Will BTC close above 100k?',
    description: 'Crypto price prediction',
    outcomeA: 'Yes',
    outcomeB: 'No',
    totalVolume: 1_000_000,
    oddsA: 50,
    oddsB: 50,
    status: 'active' as ProcessedMarket['status'],
    timeRemaining: 20,
    createdAt: 1_800_000_000,
    settledAt: null,
    creator: 'GABC',
    participantCount: 2,
    assetType: 'XLM',
    disputed: false,
    winningOutcome: null,
    ...overrides,
  };
}

describe('derivePoolStatus', () => {
  it('maps settled to resolved and past-expiry to expired', () => {
    expect(derivePoolStatus(pool({ status: 'settled' }))).toBe('resolved');
    expect(derivePoolStatus(pool({ status: 'expired' }))).toBe('expired');
    expect(derivePoolStatus(pool({ status: 'active' }))).toBe('active');
  });

  it('treats the cancelled flag as highest precedence', () => {
    expect(derivePoolStatus(pool({ status: 'expired', cancelled: true }))).toBe('cancelled');
  });
});

describe('filterPools', () => {
  const pools = [
    pool({ poolId: 1, title: 'BTC election pool', status: 'active', createdAt: 30 }),
    pool({ poolId: 2, title: 'ETH staking pool', description: 'btc hedge', status: 'settled', createdAt: 20 }),
    pool({ poolId: 3, title: 'Cancelled BTC pool', cancelled: true, createdAt: 10 }),
    pool({ poolId: 4, title: 'Old BTC pool', status: 'expired', createdAt: 40 }),
  ];

  it('filters by status', () => {
    expect(filterPools(pools, filters({ status: 'resolved' })).map((p) => p.poolId)).toEqual([2]);
    expect(filterPools(pools, filters({ status: 'cancelled' })).map((p) => p.poolId)).toEqual([3]);
    expect(filterPools(pools, filters({ status: 'active' })).map((p) => p.poolId)).toEqual([1]);
  });

  it('searches across title and description, case-insensitively', () => {
    // pool 2 matches on description ("btc hedge"), others on title.
    const ids = filterPools(pools, filters({ search: 'BTC' })).map((p) => p.poolId);
    expect(ids).toEqual([4, 1, 2, 3]); // newest-first by createdAt (40, 30, 20, 10)
  });

  it('combines status and search', () => {
    expect(
      filterPools(pools, filters({ search: 'btc', status: 'expired' })).map((p) => p.poolId),
    ).toEqual([4]);
  });

  it('returns newest pools first', () => {
    expect(filterPools(pools, filters()).map((p) => p.poolId)).toEqual([
      4, 1, 2, 3,
    ]);
  });
});

describe('countPoolsByStatus', () => {
  it('tallies each status and the total', () => {
    const counts = countPoolsByStatus([
      pool({ status: 'active' }),
      pool({ status: 'settled' }),
      pool({ status: 'expired' }),
      pool({ cancelled: true }),
    ]);
    expect(counts).toEqual({ all: 4, active: 1, resolved: 1, expired: 1, cancelled: 1 });
  });
});

describe('URL query param round-trip', () => {
  it('parses status and q params with defaults for absent filters', () => {
    const parsed = parsePoolFiltersFromParams(new URLSearchParams('status=resolved&q=btc'));
    expect(parsed).toEqual(
      filters({ search: 'btc', status: 'resolved' }),
    );
  });

  it('ignores unknown status values', () => {
    const filters = parsePoolFiltersFromParams(new URLSearchParams('status=bogus'));
    expect(filters.status).toBe('all');
  });

  it('serialises non-default filters and omits defaults', () => {
    expect(poolFiltersToParams(filters({ search: 'btc', status: 'active' })).toString()).toBe(
      'q=btc&status=active',
    );
    expect(poolFiltersToParams(filters()).toString()).toBe('');
  });

  it('round-trips categories, tags, and cross-chain filters without losing state', () => {
    const state = filters({
      search: 'btc',
      status: 'active',
      categories: ['crypto', 'politics'],
      tags: ['halving', 'election'],
      crossChainOnly: true,
    });

    const params = poolFiltersToParams(state);
    expect(params.toString()).toBe(
      'q=btc&status=active&categories=crypto%2Cpolitics&tags=halving%2Celection&crosschain=1',
    );
    expect(parsePoolFiltersFromParams(params)).toEqual(state);
  });

  it('reports whether any filter is active', () => {
    expect(hasActivePoolFilters(filters())).toBe(false);
    expect(hasActivePoolFilters(filters({ search: 'x' }))).toBe(true);
    expect(hasActivePoolFilters(filters({ status: 'expired' }))).toBe(true);
    expect(hasActivePoolFilters(filters({ categories: ['crypto'] }))).toBe(true);
    expect(hasActivePoolFilters(filters({ crossChainOnly: true }))).toBe(true);
  });
});
