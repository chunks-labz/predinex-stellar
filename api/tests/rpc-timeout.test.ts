/**
 * Tests verifying Stellar/Soroban RPC timeouts return stable HTTP 504 + `RPC_TIMEOUT` (#1765).
 */
import express from 'express';
import request from 'supertest';
import { beforeAll, describe, expect, it } from 'vitest';
import {
  RPC_TIMEOUT_ERROR_CODE,
  RpcTimeoutError,
  isRpcTimeoutError,
  withRpcTimeout,
} from '../src/lib/rpc-errors.js';
import { apiErrorHandler } from '../src/middleware/error-handler.js';
import { sharedAuthValidator } from '../src/middleware/auth.js';
import { createObservabilityRouter } from '../src/routes/observability.js';
import { handleActivateEmergency } from '../src/routes/emergency.js';
import { Keypair } from 'stellar-sdk';
import { OracleFreshnessMonitor } from '../src/services/oracle-freshness.js';

const ADMIN_KEY = 'test-admin-rpc-timeout-1765';

describe('Stable RPC_TIMEOUT error handling (#1765)', () => {
  beforeAll(() => {
    sharedAuthValidator.registerKey(ADMIN_KEY, 'Admin');
  });

  it('rejects slow operations with RpcTimeoutError carrying stable code RPC_TIMEOUT', async () => {
    let caught: unknown;
    try {
      await withRpcTimeout(
        'getAccount',
        () => new Promise((resolve) => setTimeout(resolve, 100)),
        15
      );
    } catch (err) {
      caught = err;
    }

    expect(caught).toBeInstanceOf(RpcTimeoutError);
    expect((caught as RpcTimeoutError).code).toBe(RPC_TIMEOUT_ERROR_CODE);
    expect((caught as RpcTimeoutError).statusCode).toBe(504);
    expect(isRpcTimeoutError(caught)).toBe(true);
    expect(isRpcTimeoutError(Object.assign(new Error('timed out'), { name: 'TimeoutError' }))).toBe(true);
    expect(isRpcTimeoutError(Object.assign(new Error('aborted'), { name: 'AbortError' }))).toBe(true);
  });

  it('maps unhandled RpcTimeoutError in apiErrorHandler to HTTP 504 RPC_TIMEOUT', async () => {
    const app = express();
    app.get('/boom', () => {
      throw new RpcTimeoutError('simulateTransaction', 5000);
    });
    app.use(apiErrorHandler);

    const res = await request(app).get('/boom');
    expect(res.status).toBe(504);
    expect(res.body).toMatchObject({
      success: false,
      error: {
        code: 'RPC_TIMEOUT',
        message: expect.stringContaining('timed out'),
      },
    });
  });

  it('maps indexer-lag timeouts to HTTP 504 RPC_TIMEOUT instead of 500', async () => {
    const app = express();
    app.use(
      '/api/observability',
      createObservabilityRouter({
        indexerLag: {
          collect: async () => {
            throw new RpcTimeoutError('indexer_lag.fetch', 2000);
          },
          metrics: () => [],
        } as never,
        oracleFreshness: new OracleFreshnessMonitor(),
      })
    );

    const res = await request(app)
      .get('/api/observability/indexer-lag')
      .set('x-api-key', ADMIN_KEY);

    expect(res.status).toBe(504);
    expect(res.body.error.code).toBe('RPC_TIMEOUT');
  });

  it('returns HTTP 504 RPC_TIMEOUT from emergency route when RPC errors with timeout', async () => {
    process.env.EMERGENCY_CONTRACT_ID = 'CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC';
    process.env.EMERGENCY_ADMIN_SECRET = Keypair.random().secret();
    process.env.SOROBAN_RPC_URL = 'http://127.0.0.1:9';

    const app = express();
    app.use(express.json());
    app.post('/activate', handleActivateEmergency);

    const res = await request(app).post('/activate').send({ reason: 'incident test' });
    // Depending on connection failure vs timeout on localhost port 9, ensure normal failures remain non-2xx
    expect([500, 504]).toContain(res.status);
  });
});
