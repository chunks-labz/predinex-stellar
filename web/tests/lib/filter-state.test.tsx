import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useMarketDiscovery } from '../../app/lib/hooks/useMarketDiscovery';
import {
  DEFAULT_MARKET_FILTERS,
  marketFiltersToParams,
  parseMarketFiltersFromParams,
} from '../../app/lib/market-filtering';
import type { MarketFilters, ProcessedMarket } from '../../app/lib/market-types';

const { mockWarmMarketListCache } = vi.hoisted(() => ({
  mockWarmMarketListCache: vi.fn(),
}));

vi.mock('../../app/lib/market-list-cache', () => ({
  readMarketListCache: vi.fn(() => ({ markets: [], isFresh: false })),
  readBlockHeightWarning: vi.fn(() => null),
  warmMarketListCache: mockWarmMarketListCache,
}));

function market(poolId: number, overrides: Partial<ProcessedMarket> = {}): ProcessedMarket {
  return {
    poolId,
    title: `BTC Market ${poolId}`,
    description: 'Filter regression test market',
    outcomeA: 'Yes',
    outcomeB: 'No',
    totalVolume: 500_000_000,
    oddsA: 50,
    oddsB: 50,
    status: 'active',
    winningOutcome: null,
    timeRemaining: 3_600,
    createdAt: 1_700_000_000 + poolId,
    settledAt: null,
    creator: 'GABC',
    assetType: 'XLM',
    ...overrides,
  };
}

const FULL_URL =
  'q=btc&status=open&resolution=open&asset=XLM&minVolume=10&maxVolume=100&timeRange=ending-7d&sort=volume';

beforeEach(() => {
  vi.useFakeTimers();
  mockWarmMarketListCache.mockReset();
  mockWarmMarketListCache.mockResolvedValue(
    Array.from({ length: 15 }, (_, index) => market(index + 1)),
  );
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe('market filter state regression', () => {
  it('hydrates URL filters without treating hydration as a user change', async () => {
    const urlFilters = parseMarketFiltersFromParams(new URLSearchParams(FULL_URL));
    const onFiltersChange = vi.fn();

    const { result } = renderHook(() =>
      useMarketDiscovery({
        initialFilters: urlFilters,
        externalFilters: urlFilters,
        externalFiltersKey: FULL_URL,
        onFiltersChange,
      }),
    );

    await act(async () => {
      await Promise.resolve();
    });

    expect(result.current.filters).toEqual(urlFilters);
    expect(marketFiltersToParams(result.current.filters).toString()).toBe(FULL_URL);
    expect(onFiltersChange).not.toHaveBeenCalled();
  });

  it('preserves all other dimensions when a single filter changes and resets pagination', async () => {
    const urlFilters = parseMarketFiltersFromParams(new URLSearchParams(FULL_URL));
    const onFiltersChange = vi.fn();

    const { result } = renderHook(() =>
      useMarketDiscovery({
        initialFilters: urlFilters,
        externalFilters: urlFilters,
        externalFiltersKey: FULL_URL,
        onFiltersChange,
      }),
    );

    await act(async () => {
      await Promise.resolve();
    });
    // 15 matches across 12-per-page pagination => page 2 is valid.
    expect(result.current.pagination.totalPages).toBe(2);
    act(() => result.current.setPage(2));
    expect(result.current.pagination.currentPage).toBe(2);

    act(() => result.current.setResolutionFilter('resolving'));

    expect(result.current.filters).toEqual({
      ...urlFilters,
      resolution: 'resolving',
    });
    expect(result.current.pagination.currentPage).toBe(1);
    expect(onFiltersChange).toHaveBeenLastCalledWith({
      ...urlFilters,
      resolution: 'resolving',
    });
    expect(marketFiltersToParams(result.current.filters).get('q')).toBe('btc');
    expect(marketFiltersToParams(result.current.filters).get('asset')).toBe('XLM');
    expect(marketFiltersToParams(result.current.filters).get('sort')).toBe('volume');
  });

  it('applies external URL changes and avoids churn when the URL is unchanged', async () => {
    const initialFilters = parseMarketFiltersFromParams(new URLSearchParams('q=btc'));
    const onFiltersChange = vi.fn();

    const { result, rerender } = renderHook(
      ({ externalFilters, key }) =>
        useMarketDiscovery({
          initialFilters,
          externalFilters,
          externalFiltersKey: key,
          onFiltersChange,
        }),
      { initialProps: { externalFilters: initialFilters, key: 'q=btc' } },
    );

    await act(async () => {
      await Promise.resolve();
    });
    const hydratedFilters = result.current.filters;

    const unchanged = parseMarketFiltersFromParams(new URLSearchParams('q=btc'));
    rerender({ externalFilters: unchanged, key: 'q=btc' });
    expect(result.current.filters).toBe(hydratedFilters);
    expect(onFiltersChange).not.toHaveBeenCalled();

    const next = parseMarketFiltersFromParams(new URLSearchParams(FULL_URL));
    rerender({ externalFilters: next, key: FULL_URL });

    expect(result.current.filters).toEqual(next);
    expect(onFiltersChange).toHaveBeenCalledTimes(1);
    expect(onFiltersChange).toHaveBeenLastCalledWith(next);
  });

  it('applies a saved preset atomically and reset clears all filter state', async () => {
    const onFiltersChange = vi.fn();
    const preset: MarketFilters = {
      ...DEFAULT_MARKET_FILTERS,
      search: 'eth',
      status: 'disputed',
      resolution: 'resolving',
      asset: 'USDC',
      minVolume: '5',
      maxVolume: '50',
      timeRange: 'created-30d',
      sortBy: 'participants',
    };

    const { result } = renderHook(() =>
      useMarketDiscovery({ onFiltersChange }),
    );

    await act(async () => {
      await Promise.resolve();
    });

    act(() => result.current.setFilters(preset));
    expect(result.current.filters).toEqual(preset);
    expect(result.current.hasActiveFilters).toBe(true);
    expect(onFiltersChange).toHaveBeenLastCalledWith(preset);

    act(() => result.current.resetFilters());
    expect(result.current.filters).toEqual(DEFAULT_MARKET_FILTERS);
    expect(result.current.hasActiveFilters).toBe(false);
    expect(marketFiltersToParams(result.current.filters).toString()).toBe('');
    expect(onFiltersChange).toHaveBeenLastCalledWith(DEFAULT_MARKET_FILTERS);
  });

  it('normalizes unknown or malformed filters back to defaults on URL round-trip', () => {
    const parsed = parseMarketFiltersFromParams(
      new URLSearchParams('status=bogus&resolution=bogus&timeRange=bogus&sort=bogus'),
    );

    expect(parsed).toEqual(DEFAULT_MARKET_FILTERS);
    expect(marketFiltersToParams(parsed).toString()).toBe('');
  });
});
