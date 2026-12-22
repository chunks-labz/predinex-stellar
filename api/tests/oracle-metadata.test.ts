import { describe, it, expect, vi, beforeEach } from 'vitest';
import request from 'supertest';
import express from 'express';
import {
  OracleMetadata,
  OracleMetadataCache,
  OracleMetadataFetcher,
} from '../src/services/oracle-metadata.js';
import { createObservabilityRouter } from '../src/routes/observability.js';
import { IndexerLagMonitor } from '../src/services/indexer-lag.js';
import { OracleFreshnessMonitor } from '../src/services/oracle-freshness.js';
import { sharedAuthValidator } from '../src/middleware/auth.js';

function sampleMetadata(feed: string, overrides: Partial<OracleMetadata> = {}): OracleMetadata {
  return {
    feed,
    provider: 'pyth',
    decimals: 7,
    heartbeatSeconds: 60,
    description: `${feed} spot price feed`,
    ...overrides,
  };
}

describe('OracleMetadataCache', () => {
  let now: number;

  beforeEach(() => {
    now = 1_700_000_000_000;
  });

  it('caches fetched oracle metadata until TTL expires', async () => {
    const fetcher = vi.fn(async (feed: string) => sampleMetadata(feed));
    const cache = new OracleMetadataCache({ ttlMs: 30_000, now: () => now, fetcher });

    const first = await cache.get('pair:XLM/USDC');
    const second = await cache.get('pair:XLM/USDC');

    expect(first).toEqual(sampleMetadata('pair:XLM/USDC'));
    expect(second).toEqual(sampleMetadata('pair:XLM/USDC'));
    expect(fetcher).toHaveBeenCalledTimes(1);
    expect(cache.stats()).toMatchObject({ hits: 1, misses: 1, size: 1, ttlMs: 30_000 });

    now += 30_000;
    const third = await cache.get('pair:XLM/USDC');
    expect(third).toEqual(sampleMetadata('pair:XLM/USDC'));
    expect(fetcher).toHaveBeenCalledTimes(2);
    expect(cache.stats()).toMatchObject({ hits: 1, misses: 2, size: 1 });
  });

  it('deduplicates concurrent in-flight fetches for the same feed', async () => {
    let resolveFetch!: (value: OracleMetadata) => void;
    const fetcher = vi.fn(
      () =>
        new Promise<OracleMetadata>((resolve) => {
          resolveFetch = resolve;
        })
    );
    const cache = new OracleMetadataCache({ ttlMs: 10_000, now: () => now, fetcher });

    const p1 = cache.get('42');
    const p2 = cache.get('pool:42');
    resolveFetch(sampleMetadata('pool:42'));

    const [r1, r2] = await Promise.all([p1, p2]);
    expect(r1).toEqual(sampleMetadata('pool:42'));
    expect(r2).toEqual(sampleMetadata('pool:42'));
    expect(fetcher).toHaveBeenCalledTimes(1);
  });

  it('does not cache null responses and supports explicit invalidation', async () => {
    const fetcher = vi
      .fn<OracleMetadataFetcher>()
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce(sampleMetadata('pool:7'))
      .mockResolvedValueOnce(sampleMetadata('pool:7', { heartbeatSeconds: 120 }));

    const cache = new OracleMetadataCache({ ttlMs: 60_000, now: () => now, fetcher });

    expect(await cache.get('7')).toBeNull();
    expect(cache.size()).toBe(0);

    const populated = await cache.get('7');
    expect(populated?.heartbeatSeconds).toBe(60);
    expect(cache.peek('pool:7')?.heartbeatSeconds).toBe(60);

    cache.invalidate('pool:7');
    expect(cache.peek('pool:7')).toBeNull();

    const refreshed = await cache.get('7');
    expect(refreshed?.heartbeatSeconds).toBe(120);
  });

  it('returns defensive clones so caller mutations do not corrupt the cache', async () => {
    const cache = new OracleMetadataCache({ ttlMs: 60_000, now: () => now });
    cache.set('pair:BTC/USD', sampleMetadata('pair:BTC/USD', { extra: { tier: 'primary' } }));

    const entry = await cache.get('pair:BTC/USD');
    entry!.provider = 'mutated';
    entry!.extra!.tier = 'corrupted';

    const freshRead = await cache.get('pair:BTC/USD');
    expect(freshRead?.provider).toBe('pyth');
    expect(freshRead?.extra?.tier).toBe('primary');
  });

  it('evicts the oldest entry when maxEntries is exceeded', () => {
    const cache = new OracleMetadataCache({ ttlMs: 60_000, maxEntries: 2, now: () => now });
    cache.set('pool:1', sampleMetadata('pool:1'));
    cache.set('pool:2', sampleMetadata('pool:2'));
    cache.set('pool:3', sampleMetadata('pool:3'));

    expect(cache.size()).toBe(2);
    expect(cache.peek('pool:1')).toBeNull();
    expect(cache.peek('pool:2')).not.toBeNull();
    expect(cache.peek('pool:3')).not.toBeNull();
  });

  it('serves cached metadata over GET /api/observability/oracle-metadata/:feed', async () => {
    const adminKey = 'test-admin-key-oracle-metadata';
    sharedAuthValidator.registerKey(adminKey, 'Admin');

    const fetcher = vi.fn(async (feed: string) => sampleMetadata(feed));
    const oracleMetadata = new OracleMetadataCache({ ttlMs: 30_000, now: () => now, fetcher });
    const app = express();
    app.use(
      '/api/observability',
      createObservabilityRouter({
        indexerLag: new IndexerLagMonitor(),
        oracleFreshness: new OracleFreshnessMonitor(),
        oracleMetadata,
      })
    );

    const first = await request(app)
      .get('/api/observability/oracle-metadata/42')
      .set('x-api-key', adminKey);
    expect(first.status).toBe(200);
    expect(first.body.cached).toBe(false);
    expect(first.body.data).toMatchObject({ feed: 'pool:42', provider: 'pyth' });

    const second = await request(app)
      .get('/api/observability/oracle-metadata/pool:42')
      .set('x-api-key', adminKey);
    expect(second.status).toBe(200);
    expect(second.body.cached).toBe(true);
    expect(fetcher).toHaveBeenCalledTimes(1);
  });
});
