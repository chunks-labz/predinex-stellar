import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import request from 'supertest';
import express from 'express';
import {
  createMarketsRouter,
  InMemoryMarketSource,
  MarketSummary,
  OptimisticLockError,
} from '../src/routes/markets.js';
import { sharedRateLimiter, strictRateLimiter } from '../src/middleware/rate-limit.js';
import { sharedAuthValidator } from '../src/middleware/auth.js';

const ADMIN_KEY = 'test-admin-key-optimistic-lock';
const USER_KEY = 'test-user-key-optimistic-lock';

function makeMarket(id: number, overrides: Partial<MarketSummary> = {}): MarketSummary {
  return {
    id,
    title: `Market ${id}`,
    outcomes: ['Yes', 'No'],
    status: 'open',
    expiry: 1_700_000_000 + id,
    totalVolume: '1000',
    ...overrides,
  };
}

describe('Market updates optimistic locking (#1772)', () => {
  let app: express.Express;
  let source: InMemoryMarketSource;

  beforeAll(() => {
    sharedAuthValidator.registerKey(ADMIN_KEY, 'Admin');
    sharedAuthValidator.registerKey(USER_KEY, 'User');
  });

  beforeEach(() => {
    sharedRateLimiter.reset();
    strictRateLimiter.reset();
    source = new InMemoryMarketSource([makeMarket(1), makeMarket(2, { version: 3 })]);
    app = express();
    app.use(express.json());
    app.use('/api/markets', createMarketsRouter(source));
  });

  const asAdmin = (req: request.Test) => req.set('x-api-key', ADMIN_KEY);

  it('updates a market when version matches and increments version', async () => {
    const res = await asAdmin(
      request(app)
        .patch('/api/markets/1')
        .send({ version: 1, title: 'Updated Market 1', totalVolume: '2500' })
    );

    expect(res.status).toBe(200);
    expect(res.headers.etag).toBe('"2"');
    expect(res.body.data).toMatchObject({
      id: 1,
      title: 'Updated Market 1',
      totalVolume: '2500',
      version: 2,
    });
  });

  it('supports If-Match header for optimistic locking', async () => {
    const res = await asAdmin(
      request(app)
        .patch('/api/markets/2')
        .set('If-Match', '"3"')
        .send({ title: 'Updated via ETag' })
    );

    expect(res.status).toBe(200);
    expect(res.headers.etag).toBe('"4"');
    expect(res.body.data).toMatchObject({ id: 2, title: 'Updated via ETag', version: 4 });
  });

  it('rejects stale versions with 409 VERSION_CONFLICT', async () => {
    const first = await asAdmin(
      request(app).patch('/api/markets/1').send({ version: 1, title: 'First Writer' })
    );
    expect(first.status).toBe(200);

    const stale = await asAdmin(
      request(app).patch('/api/markets/1').send({ version: 1, title: 'Stale Writer' })
    );
    expect(stale.status).toBe(409);
    expect(stale.body.error).toMatchObject({
      code: 'VERSION_CONFLICT',
      details: { expectedVersion: 1, actualVersion: 2 },
    });
    expect((await source.get(1))?.title).toBe('First Writer');
  });

  it('requires version or If-Match on PATCH /:id', async () => {
    const res = await asAdmin(
      request(app).patch('/api/markets/1').send({ title: 'Missing Version' })
    );

    expect(res.status).toBe(400);
    expect(res.body.error.code).toBe('VALIDATION_ERROR');
  });

  it('rejects non-admin updates with 403', async () => {
    const res = await request(app)
      .patch('/api/markets/1')
      .set('x-api-key', USER_KEY)
      .send({ version: 1, title: 'Unauthorized' });

    expect(res.status).toBe(403);
    expect(res.body.error.code).toBe('FORBIDDEN');
  });

  it('enforces optimistic locking on cancel and restore when version is supplied', async () => {
    const conflict = await asAdmin(
      request(app).post('/api/markets/2/cancel').send({ version: 2, reason: 'stale' })
    );
    expect(conflict.status).toBe(409);
    expect(conflict.body.error.code).toBe('VERSION_CONFLICT');

    const cancelled = await asAdmin(
      request(app).post('/api/markets/2/cancel').send({ version: 3, reason: 'valid' })
    );
    expect(cancelled.status).toBe(200);
    expect(cancelled.body.data.version).toBe(4);

    const restored = await asAdmin(
      request(app).post('/api/markets/2/restore').set('If-Match', '"4"')
    );
    expect(restored.status).toBe(200);
    expect(restored.body.data.version).toBe(5);
  });

  it('throws OptimisticLockError directly from InMemoryMarketSource.update on conflict', async () => {
    await expect(source.update(1, { title: 'Nope' }, 99)).rejects.toBeInstanceOf(
      OptimisticLockError
    );
  });
});
