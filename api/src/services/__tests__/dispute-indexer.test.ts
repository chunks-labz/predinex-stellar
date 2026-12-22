import { describe, expect, it } from 'vitest';
import express from 'express';
import request from 'supertest';
import { DisputeIndexer } from '../dispute-indexer.js';
import { DisputeStore } from '../dispute-store.js';
import { createMarketsRouter, InMemoryMarketSource } from '../../routes/markets.js';

describe('DisputeIndexer and pool dispute API (#1861)', () => {
  it('indexes pool_disputed and dispute_resolved events idempotently', () => {
    const store = new DisputeStore();
    const indexer = new DisputeIndexer(store);

    const first = indexer.process({
      eventId: 'tx_1:0',
      type: 'pool_disputed',
      poolId: 7,
      actor: 'GDISPUTER111',
      timestamp: 1_700_000_100,
      disputedOutcome: 1,
      ledgerSequence: 501,
    });
    expect(first.ingested).toBe(true);
    expect(first.summary.disputeStatus).toBe('disputed');
    expect(first.summary.disputeHistory).toHaveLength(1);

    // Re-indexing the same eventId does not duplicate history rows
    const replay = indexer.process({
      eventId: 'tx_1:0',
      type: 'pool_disputed',
      poolId: 7,
      actor: 'GDISPUTER111',
      timestamp: 1_700_000_100,
      disputedOutcome: 1,
      ledgerSequence: 501,
    });
    expect(replay.ingested).toBe(false);
    expect(replay.summary.disputeHistory).toHaveLength(1);

    // Resolution event transitions status to resolved
    const resolved = indexer.process({
      eventId: 'tx_2:0',
      type: 'dispute_resolved',
      poolId: 7,
      actor: 'GADMIN222',
      timestamp: 1_700_000_500,
      ledgerSequence: 520,
    });
    expect(resolved.ingested).toBe(true);
    expect(resolved.summary.disputeStatus).toBe('resolved');
    expect(resolved.summary.disputeHistory).toHaveLength(2);
  });

  it('exposes indexed dispute status and history on GET /api/markets/:id and /disputes', async () => {
    const store = new DisputeStore();
    const indexer = new DisputeIndexer(store);
    indexer.process({
      eventId: 'tx_abc:0',
      type: 'pool_disputed',
      poolId: 12,
      actor: 'GDISPUTER999',
      timestamp: 1_700_001_000,
    });

    const source = new InMemoryMarketSource([
      {
        id: 12,
        title: 'Test Market 12',
        outcomes: ['Yes', 'No'],
        status: 'settled',
        expiry: 1_800_000_000,
        totalVolume: '1000',
        version: 1,
      },
    ]);

    const app = express();
    app.use(express.json());
    app.use('/api/markets', createMarketsRouter(source, undefined, { disputeStore: store }));

    const detailRes = await request(app).get('/api/markets/12');
    expect(detailRes.status).toBe(200);
    expect(detailRes.body.data.id).toBe(12);
    expect(detailRes.body.data.disputeStatus).toBe('disputed');
    expect(detailRes.body.data.disputeOpenedAt).toBe(new Date(1_700_001_000 * 1000).toISOString());
    expect(detailRes.body.data.disputeHistory).toHaveLength(1);

    const historyRes = await request(app).get('/api/markets/12/disputes');
    expect(historyRes.status).toBe(200);
    expect(historyRes.body.data.poolId).toBe(12);
    expect(historyRes.body.data.disputeStatus).toBe('disputed');
    expect(historyRes.body.data.disputeHistory).toHaveLength(1);
  });
});
