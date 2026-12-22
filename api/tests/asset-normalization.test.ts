import { describe, it, expect } from 'vitest';
import request from 'supertest';
import express from 'express';
import { normalizeAssetIdentifier, normalizeAssetPair } from '../src/lib/asset.js';
import { SimulationRouteHandler } from '../src/routes/simulation.js';
import { MevProtectionService } from '../src/services/mev.service.js';
import { InsuranceEngine } from '../src/services/insurance-engine.js';
import { InsuranceRouteHandler } from '../src/routes/insurance.js';
import { OracleFreshnessMonitor } from '../src/services/oracle-freshness.js';
import { OracleMetadataCache } from '../src/services/oracle-metadata.js';

describe('Asset identifier normalization (#1771)', () => {
  it('normalizes native, symbol, CODE:ISSUER, and contract asset identifiers', () => {
    expect(normalizeAssetIdentifier('native')).toBe('XLM');
    expect(normalizeAssetIdentifier('  xlm:native ')).toBe('XLM');
    expect(normalizeAssetIdentifier(' xlm ')).toBe('XLM');
    expect(normalizeAssetIdentifier('usdc')).toBe('USDC');
    expect(
      normalizeAssetIdentifier('usdc:ga5zsejyb37jrc5avcia5mop4rhtm335x2kgx3ihojapp5re34k4kzvn')
    ).toBe('USDC:GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN');
    expect(
      normalizeAssetIdentifier('cdlzfc3syjydzt7k67vz75hpjvieuvnixf47zg2fb2rmqqvu2hhgcysc')
    ).toBe('CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC');
    expect(normalizeAssetIdentifier('', 'xlm')).toBe('XLM');
    expect(normalizeAssetPair(' xlm / usdc ')).toBe('XLM/USDC');
  });

  it('normalizes asset identifiers in simulation inputs, shocks, deltas, and warnings', () => {
    const res = SimulationRouteHandler.handleSimulate({
      collaterals: [
        {
          asset: ' native ',
          amount: '10000',
          priceUsd: 1.0,
          liquidationThresholdBps: undefined,
          collateralFactorBps: 7500,
        },
      ],
      borrows: [
        {
          asset: ' usdc ',
          borrowedAmount: '4000',
          priceUsd: 1.0,
          borrowRateBps: 500,
        },
      ],
      priceShocks: [{ asset: ' xlm ', shockBps: -2000 }],
      collateralDeltas: [{ asset: 'XLM:native', deltaAmount: '0' }],
    });

    expect(res.success).toBe(true);
    expect(res.data?.simulatedCollateralUsd).toBe(8000);
    expect(res.data?.warnings?.[0].asset).toBe('XLM');
  });

  it('matches normalized asset identifiers in MEV protection evaluation', () => {
    const service = new MevProtectionService();
    const now = 1_700_000_050;
    const result = service.evaluateOperation(
      {
        id: 'op-1',
        actor: 'GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF',
        poolId: 'pool-1',
        asset: 'native',
        side: 'deposit',
        amount: 100,
        submittedAt: now - 40,
      },
      {
        poolId: 'pool-1',
        asset: ' xlm ',
        quotedPrice: 1,
        expectedExecutionPrice: 1,
        liquidityDepth: 100_000,
        observedAt: now - 5,
      },
      now
    );

    expect(result.reasons).not.toContain('quote does not match operation pool and asset');
    expect(result.decision).toBe('allow');
  });

  it('normalizes underwriting assets and asset filters on insurance pools', async () => {
    const engine = new InsuranceEngine();
    engine.createPool({
      poolId: 2,
      underwritingAsset: ' usdc ',
      totalStaked: '1000',
      totalShares: '1000',
      activeCoverAmount: '0',
      availableReserves: '1000',
      maxCapacity: '5000',
      minSolvencyRatioBps: 15000,
      basePremiumRateBps: 200,
      utilizationMultiplierBps: 500,
      isPaused: false,
    });

    const handler = new InsuranceRouteHandler(engine);
    const app = express();
    app.get('/pools', (req, res) => {
      const asset = typeof req.query.asset === 'string' ? req.query.asset : undefined;
      res.json(handler.handleListPools(asset));
    });

    const filtered = await request(app).get('/pools?asset=%20usdc%20');
    expect(filtered.status).toBe(200);
    expect(filtered.body.data).toHaveLength(1);
    expect(filtered.body.data[0].underwritingAsset).toBe('USDC');

    const byContract = await request(app).get(
      '/pools?asset=cdlzfc3syjydzt7k67vz75hpjvieuvnixf47zg2fb2rmqqvu2hhgcysc'
    );
    expect(byContract.status).toBe(200);
    expect(byContract.body.data).toHaveLength(1);
    expect(byContract.body.data[0].poolId).toBe(1);
  });

  it('normalizes pair and asset feed keys in oracle freshness and metadata cache', async () => {
    const freshness = new OracleFreshnessMonitor({ now: () => 1_700_000_000_000 });
    const record = freshness.recordUpdate('pair: xlm / usdc ', 1_700_000_000_000);
    expect(record.feed).toBe('pair:XLM/USDC');
    expect(freshness.getFeed('pair:XLM/USDC')?.feed).toBe('pair:XLM/USDC');

    const cache = new OracleMetadataCache();
    cache.set('asset:native', {
      feed: 'asset:XLM',
      provider: 'pyth',
      decimals: 7,
      heartbeatSeconds: 60,
    });
    expect(await cache.get('asset: xlm ')).toMatchObject({ feed: 'asset:XLM' });
  });
});
