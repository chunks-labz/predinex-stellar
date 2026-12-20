/**
 * Bounded pagination verification across all admin listing endpoints (#1764).
 */
import express from 'express';
import request from 'supertest';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { createMarketsRouter, InMemoryMarketSource } from '../src/routes/markets.js';
import { createObservabilityRouter } from '../src/routes/observability.js';
import { sharedAuthValidator } from '../src/middleware/auth.js';
import { sharedRateLimiter } from '../src/middleware/rate-limit.js';
import { MarketCreationMonitor } from '../src/services/market-creation-monitor.js';
import { OracleFreshnessMonitor } from '../src/services/oracle-freshness.js';
import { IndexerLagMonitor } from '../src/services/indexer-lag.js';

const ADMIN_KEY = 'test-admin-pagination-1764';

describe('Bounded pagination in admin listing endpoints (#1764)', () => {
  beforeAll(() => {
    sharedAuthValidator.registerKey(ADMIN_KEY, 'Admin');
  });

  beforeEach(() => {
    sharedRateLimiter.reset();
  });

  it('bounds /api/markets/admin/cancelled limit and offset', async () => {
    const cancelledMarkets = Array.from({ length: 120 }, (_, i) => ({
      id: i + 1,
      title: `Cancelled #${i + 1}`,
      outcomes: ['Yes', 'No'],
      status: 'cancelled' as const,
      expiry: 1_900_000_000,
      totalVolume: '0',
    }));

    const app = express();
    app.use('/api/markets', createMarketsRouter(new InMemoryMarketSource(cancelledMarkets)));

    const capped = await request(app)
      .get('/api/markets/admin/cancelled?limit=500')
      .set('x-api-key', ADMIN_KEY);
    expect(capped.status).toBe(200);
    expect(capped.body.data).toHaveLength(100);
    expect(capped.body.pagination).toMatchObject({ total: 120, limit: 100, hasMore: true });

    const excessOffset = await request(app)
      .get('/api/markets/admin/cancelled?offset=10001')
      .set('x-api-key', ADMIN_KEY);
    expect(excessOffset.status).toBe(400);
    expect(excessOffset.body.error.code).toBe('VALIDATION_ERROR');
  });

  it('bounds /api/markets/admin/audit, rejects cursor+offset, and handles unknown cursors', async () => {
    const auditEntries = Array.from({ length: 5 }, (_, i) => ({
      id: i + 1,
      marketId: 1,
      action: 'cancelled' as const,
      actor: ADMIN_KEY,
      timestamp: new Date(1_750_000_000_000 + i * 1000).toISOString(),
    }));
    const source = new InMemoryMarketSource([]);
    source.getAuditLog = async () => auditEntries;

    const app = express();
    app.use('/api/markets', createMarketsRouter(source));

    const excessOffset = await request(app)
      .get('/api/markets/admin/audit?offset=10001')
      .set('x-api-key', ADMIN_KEY);
    expect(excessOffset.status).toBe(400);

    const conflict = await request(app)
      .get('/api/markets/admin/audit?cursor=2&offset=1')
      .set('x-api-key', ADMIN_KEY);
    expect(conflict.status).toBe(400);

    const missingCursor = await request(app)
      .get('/api/markets/admin/audit?cursor=9999')
      .set('x-api-key', ADMIN_KEY);
    expect(missingCursor.status).toBe(200);
    expect(missingCursor.body.data).toEqual([]);
  });

  it('bounds /api/markets/admin/creation-failures recent entries and exposes pagination metadata', async () => {
    const monitor = new MarketCreationMonitor({ threshold: 100, windowMs: 60_000, maxRecent: 60 });
    for (let i = 0; i < 55; i += 1) {
      monitor.recordFailure(
        { title: `Market ${i}`, outcomes: ['Yes', 'No'], closeTime: Math.floor(Date.now() / 1000) + 3600 },
        new Error('rpc error')
      );
    }

    const app = express();
    app.use(
      '/api/markets',
      createMarketsRouter(new InMemoryMarketSource([]), undefined, { creationMonitor: monitor })
    );

    const res = await request(app)
      .get('/api/markets/admin/creation-failures?limit=200')
      .set('x-api-key', ADMIN_KEY);
    expect(res.status).toBe(200);
    expect(res.body.data.recent).toHaveLength(50);
    expect(res.body.pagination).toMatchObject({ total: 55, limit: 50, hasMore: true });

    const invalid = await request(app)
      .get('/api/markets/admin/creation-failures?offset=10001')
      .set('x-api-key', ADMIN_KEY);
    expect(invalid.status).toBe(400);
  });

  it('bounds /api/observability/oracle-feeds with limit and offset', async () => {
    const freshness = new OracleFreshnessMonitor();
    for (let i = 0; i < 65; i += 1) {
      freshness.recordUpdate(`pool:${i + 1}`, Date.now());
    }

    const app = express();
    app.use(
      '/api/observability',
      createObservabilityRouter({
        indexerLag: new IndexerLagMonitor(),
        oracleFreshness: freshness,
      })
    );

    const page1 = await request(app)
      .get('/api/observability/oracle-feeds?limit=25&offset=0')
      .set('x-api-key', ADMIN_KEY);
    expect(page1.status).toBe(200);
    expect(page1.body.data).toHaveLength(25);
    expect(page1.body.pagination).toMatchObject({ total: 65, limit: 25, hasMore: true });

    const invalid = await request(app)
      .get('/api/observability/oracle-feeds?offset=10001')
      .set('x-api-key', ADMIN_KEY);
    expect(invalid.status).toBe(400);
  });
});
