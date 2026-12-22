import { describe, expect, it } from 'vitest';
import { DEFAULT_MARKET_FILTERS, isValidAssetCode, normalizeAssetType, parseMarketFiltersFromParams } from './market-filtering';

describe('asset code validation (#1755)', () => {
  it('accepts well-formed asset codes', () => {
    expect(isValidAssetCode('XLM')).toBe(true);
    expect(isValidAssetCode('USDC')).toBe(true);
    expect(isValidAssetCode('usdc')).toBe(true);
    expect(isValidAssetCode('A1')).toBe(true);
    expect(isValidAssetCode('ABCDEFGHIJKL')).toBe(true); // 12 chars
  });

  it('rejects malformed asset codes consistently', () => {
    expect(isValidAssetCode('')).toBe(false);
    expect(isValidAssetCode('   ')).toBe(false);
    expect(isValidAssetCode('TOO-LONG-ASSET-CODE')).toBe(false);
    expect(isValidAssetCode('USD$')).toBe(false);
    expect(isValidAssetCode('US DC')).toBe(false);
    expect(isValidAssetCode('drop table')).toBe(false);
  });

  it('normalizes malformed codes to default', () => {
    const def = normalizeAssetType(undefined);
    expect(normalizeAssetType('usdc')).toBe('USDC');
    expect(normalizeAssetType('bad$code')).toBe(def);
    expect(normalizeAssetType('')).toBe(def);
  });

  it('parseMarketFiltersFromParams falls back on malformed asset param', () => {
    const params = new URLSearchParams({ asset: 'bad$code' });
    const filters = parseMarketFiltersFromParams(params);
    expect(filters.asset).toBe(DEFAULT_MARKET_FILTERS.asset);
  });
});
