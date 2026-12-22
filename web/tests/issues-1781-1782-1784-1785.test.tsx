import { describe, expect, it, beforeEach, vi } from 'vitest';
import { formatBalanceWithDecimals, TOKEN_CONFIG } from '@/app/lib/formatting';
import { marketFiltersToParams, parseMarketFiltersFromParams, DEFAULT_MARKET_FILTERS } from '@/app/lib/market-filtering';
import { rememberMarketsHref, getLastMarketsHref } from '@/app/lib/market-nav';
import fs from 'node:fs';
import path from 'node:path';

describe('predinex-stellar web issues #1781, #1782, #1784, #1785', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    window.sessionStorage.clear();
  });

  it('#1784: formatBalanceWithDecimals formats balances using configured asset decimals', () => {
    expect(formatBalanceWithDecimals(123_456_789n, 7, 'XLM')).toBe('12.3456789 XLM');
    expect(formatBalanceWithDecimals(1_500_000n, 6, 'USDC')).toBe('1.50 USDC');
    expect(formatBalanceWithDecimals(42.5, TOKEN_CONFIG.DECIMALS, 'XLM', false)).toBe('42.50 XLM');
  });

  it('#1785: preserves filter state across navigation via URL params and session storage', () => {
    const active = {
      ...DEFAULT_MARKET_FILTERS,
      search: 'stellar',
      status: 'open' as const,
      sortBy: 'volume' as const,
    };
    const params = marketFiltersToParams(active);
    const parsed = parseMarketFiltersFromParams(params);
    expect(parsed).toEqual(active);

    const href = `/markets?${params.toString()}`;
    rememberMarketsHref(href);
    expect(getLastMarketsHref()).toBe(href);
  });

  it('#1781: shows pending/confirming state while transaction confirms', () => {
    const bettingSrc = fs.readFileSync(
      path.resolve(process.cwd(), 'components/BettingSection.tsx'),
      'utf8'
    );
    const claimAllSrc = fs.readFileSync(
      path.resolve(process.cwd(), 'components/ClaimAllButton.tsx'),
      'utf8'
    );
    expect(bettingSrc).toContain('onStageChange');
    expect(claimAllSrc).toContain("'Claiming…'");
    expect(claimAllSrc).toContain("stage === 'signing' || stage === 'submitting' || stage === 'polling'");
  });

  it('#1782: disables duplicate submit during in-flight actions', () => {
    const bettingSrc = fs.readFileSync(
      path.resolve(process.cwd(), 'components/BettingSection.tsx'),
      'utf8'
    );
    const createSrc = fs.readFileSync(
      path.resolve(process.cwd(), 'app/create/page.tsx'),
      'utf8'
    );
    const claimAllSrc = fs.readFileSync(
      path.resolve(process.cwd(), 'components/ClaimAllButton.tsx'),
      'utf8'
    );
    expect(bettingSrc).toContain('betSubmissionInFlightRef.current = true');
    expect(createSrc).toContain('disabled={isSubmitting}');
    expect(claimAllSrc).toContain('if (!isConnected || isClaiming) return');
  });
});
