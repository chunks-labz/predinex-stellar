import { describe, expect, it } from 'vitest';
import {
  DEFAULT_MARKET_FILTERS,
  filterAndSortMarkets,
  hasActiveMarketFilters,
  marketFiltersToParams,
  parseMarketFiltersFromParams,
} from '../../app/lib/market-filtering';
import type { MarketFilters, ProcessedMarket } from '../../app/lib/market-types';

function market(overrides: Partial<ProcessedMarket>): ProcessedMarket {
  return {
    poolId: 1,
    title: 'Will BTC close above 100k?',
    description: 'Crypto price prediction',
    outcomeA: 'Yes',
    outcomeB: 'No',
    totalVolume: 10_000_000,
    oddsA: 50,
    oddsB: 50,
    status: 'active',
    timeRemaining: 2 * 60 * 60, // #1284: seconds, not blocks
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

const baseFilters: MarketFilters = { ...DEFAULT_MARKET_FILTERS };

describe('market filtering', () => {
  it('combines search, status, asset, volume, and time range filters', () => {
    const markets = [
      // Volumes are stroops: 3 XLM = 30_000_000, and the 2–4 XLM filter window
      // only matches with the 10_000_000 stroops-per-unit conversion (#1285).
      market({ poolId: 1, title: 'BTC election pool', totalVolume: 30_000_000, timeRemaining: 5 * 3600 }),
      market({ poolId: 2, title: 'ETH election pool', totalVolume: 5_000_000, timeRemaining: 5 * 3600 }),
      market({ poolId: 3, title: 'BTC settled pool', status: 'settled', totalVolume: 50_000_000 }),
      market({ poolId: 4, title: 'BTC USD pool', assetType: 'USD', totalVolume: 50_000_000 }),
    ];

    const result = filterAndSortMarkets(markets, {
      ...baseFilters,
      search: 'btc',
      status: 'open',
      asset: 'XLM',
      minVolume: '2',
      maxVolume: '4',
      timeRange: 'ending-24h',
    });

    expect(result.map((item) => item.poolId)).toEqual([1]);
  });

  it('shows no results for unmatched search terms', () => {
    const result = filterAndSortMarkets([market({ title: 'Solar weather pool' })], {
      ...baseFilters,
      search: 'not-present',
    });

    expect(result).toEqual([]);
  });

  it('filters markets by resolution stage', () => {
    const markets = [
      market({ poolId: 1, status: 'active' }),
      market({ poolId: 2, status: 'expired' }),
      market({ poolId: 3, status: 'disputed' }),
      market({ poolId: 4, status: 'settled' }),
      market({ poolId: 5, status: 'frozen' }),
    ];

    expect(filterAndSortMarkets(markets, { ...baseFilters, resolution: 'open' }).map((m) => m.poolId)).toEqual([1]);
    // Same createdAt defaults tie-break by poolId descending under the newest sort.
    expect(filterAndSortMarkets(markets, { ...baseFilters, resolution: 'resolving' }).map((m) => m.poolId)).toEqual([
      3, 2,
    ]);
    expect(filterAndSortMarkets(markets, { ...baseFilters, resolution: 'resolved' }).map((m) => m.poolId)).toEqual([4]);
    expect(filterAndSortMarkets(markets, { ...baseFilters, resolution: 'all' })).toHaveLength(5);
  });

  it('can filter deprecated markets without folding them into settled ones', () => {
    const markets = [
      market({ poolId: 1, status: 'active' }),
      market({ poolId: 2, status: 'settled', totalVolume: 20_000_000 }),
      market({ poolId: 3, status: 'deprecated', deprecated: true, totalVolume: 30_000_000 }),
    ];

    expect(filterAndSortMarkets(markets, { ...baseFilters, status: 'deprecated' }).map((m) => m.poolId)).toEqual([
      3,
    ]);
    expect(filterAndSortMarkets(markets, { ...baseFilters, status: 'settled' }).map((m) => m.poolId)).toEqual([2]);
    expect(filterAndSortMarkets(markets, { ...baseFilters, resolution: 'resolved' }).map((m) => m.poolId)).toEqual([2]);
    expect(filterAndSortMarkets(markets, baseFilters)).toHaveLength(3);

    const params = marketFiltersToParams({ ...baseFilters, status: 'deprecated' });
    expect(params.get('status')).toBe('deprecated');
    expect(parseMarketFiltersFromParams(params).status).toBe('deprecated');
  });

  it('round-trips the resolution filter through URL params', () => {
    const params = marketFiltersToParams({ ...baseFilters, resolution: 'resolved' });
    expect(params.toString()).toBe('resolution=resolved');
    expect(parseMarketFiltersFromParams(params).resolution).toBe('resolved');
    expect(hasActiveMarketFilters({ ...baseFilters, resolution: 'resolving' })).toBe(true);
  });

  it('sorts by newest, ending soon, highest volume, and most participants', () => {
    const markets = [
      market({ poolId: 1, createdAt: 10, timeRemaining: 3000, totalVolume: 20_000_000, participantCount: 2 }),
      market({ poolId: 2, createdAt: 30, timeRemaining: 1000, totalVolume: 10_000_000, participantCount: 5 }),
      market({ poolId: 3, createdAt: 20, timeRemaining: 2000, totalVolume: 40_000_000, participantCount: 1 }),
    ];

    expect(filterAndSortMarkets(markets, { ...baseFilters, sortBy: 'newest' }).map((item) => item.poolId)).toEqual([
      2,
      3,
      1,
    ]);
    expect(
      filterAndSortMarkets(markets, { ...baseFilters, sortBy: 'ending-soon' }).map((item) => item.poolId),
    ).toEqual([2, 3, 1]);
    expect(filterAndSortMarkets(markets, { ...baseFilters, sortBy: 'volume' }).map((item) => item.poolId)).toEqual([
      3,
      1,
      2,
    ]);
    expect(
      filterAndSortMarkets(markets, { ...baseFilters, sortBy: 'participants' }).map((item) => item.poolId),
    ).toEqual([2, 1, 3]);
  });

  it('restores filters from URL params and omits defaults when serializing', () => {
    const params = new URLSearchParams(
      'q=btc&status=open&asset=XLM&minVolume=10&maxVolume=100&timeRange=ending-7d&sort=volume',
    );

    const parsed = parseMarketFiltersFromParams(params);
    expect(parsed).toEqual({
      search: 'btc',
      status: 'open',
      resolution: 'all',
      asset: 'XLM',
      minVolume: '10',
      maxVolume: '100',
      timeRange: 'ending-7d',
      sortBy: 'volume',
    });
    expect(marketFiltersToParams(parsed).toString()).toBe(
      'q=btc&status=open&asset=XLM&minVolume=10&maxVolume=100&timeRange=ending-7d&sort=volume',
    );
  });

  it('reset/default filters produce clean URLs', () => {
    expect(hasActiveMarketFilters(DEFAULT_MARKET_FILTERS)).toBe(false);
    expect(marketFiltersToParams(DEFAULT_MARKET_FILTERS).toString()).toBe('');
  });

  it('uses volume as deterministic tiebreaker when ending-soon timeRemaining matches', () => {
    const markets = [
      market({ poolId: 10, status: 'active', timeRemaining: 1000, totalVolume: 10_000_000 }),
      market({ poolId: 11, status: 'active', timeRemaining: 1000, totalVolume: 50_000_000 }),
      market({ poolId: 12, status: 'settled', timeRemaining: 500, totalVolume: 90_000_000 }),
    ];

    expect(
      filterAndSortMarkets(markets, { ...baseFilters, sortBy: 'ending-soon' }).map((m) => m.poolId),
    ).toEqual([11, 10, 12]);
  });
});
