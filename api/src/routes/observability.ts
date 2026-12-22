import { Router, type Request, type Response } from 'express';
import { requireAdmin } from '../middleware/auth.js';
import { logger, serializeError } from '../lib/logger.js';
import { sendRpcTimeoutResponse } from '../lib/rpc-errors.js';
import { buildPageMeta, parseAdminPagination } from '../services/pagination.js';
import {
  defaultIndexerLagMonitor,
  type IndexerLagMonitor,
} from '../services/indexer-lag.js';
import {
  defaultOracleFreshnessMonitor,
  type OracleFreshnessMonitor,
} from '../services/oracle-freshness.js';
import {
  defaultOracleMetadataCache,
  type OracleMetadataCache,
} from '../services/oracle-metadata.js';

export interface ObservabilityServices {
  indexerLag: IndexerLagMonitor;
  oracleFreshness: OracleFreshnessMonitor;
  oracleMetadata?: OracleMetadataCache;
}

const defaults: ObservabilityServices = {
  indexerLag: defaultIndexerLagMonitor,
  oracleFreshness: defaultOracleFreshnessMonitor,
  oracleMetadata: defaultOracleMetadataCache,
};

export function createObservabilityRouter(services: ObservabilityServices = defaults): Router {
  const router = Router();
  router.use(requireAdmin);

  router.get('/indexer-lag', async (_req: Request, res: Response) => {
    try {
      const data = await services.indexerLag.collect();
      res.json({ success: true, data, timestamp: new Date().toISOString() });
    } catch (error) {
      if (sendRpcTimeoutResponse(res, error)) return;
      res.status(500).json({
        success: false,
        error: {
          code: 'OBSERVABILITY_ERROR',
          message: error instanceof Error ? error.message : 'Failed to collect indexer lag',
        },
        timestamp: new Date().toISOString(),
      });
    }
  });

  router.get('/oracle-feeds', (req: Request, res: Response) => {
    const parsedPage = parseAdminPagination(req.query as Record<string, unknown>, {
      limit: 50,
      maxLimit: 100,
    });
    if (!parsedPage.ok) {
      res.status(400).json({
        success: false,
        error: {
          code: 'VALIDATION_ERROR',
          message: 'Invalid pagination parameters',
          details: parsedPage.errors,
        },
        timestamp: new Date().toISOString(),
      });
      return;
    }

    const { params } = parsedPage;
    const allRecords = services.oracleFreshness.check();
    const data =
      params.offset < allRecords.length
        ? allRecords.slice(params.offset, params.offset + params.limit)
        : [];
    res.json({
      success: true,
      data,
      pagination: buildPageMeta(allRecords.length, params, data.length),
      timestamp: new Date().toISOString(),
    });
  });

  router.post('/oracle-feeds', (req: Request, res: Response) => {
    const body = req.body as Record<string, unknown> | undefined;
    if (typeof body?.feed !== 'string') {
      res.status(400).json({
        success: false,
        error: { code: 'VALIDATION_ERROR', message: 'feed must be a string' },
        timestamp: new Date().toISOString(),
      });
      return;
    }
    try {
      let updatedAt: number | undefined;
      if (body.updatedAt !== undefined) {
        if (typeof body.updatedAt !== 'number' || !Number.isFinite(body.updatedAt)) {
          throw new TypeError('updatedAt must be a finite numeric timestamp');
        }
        updatedAt = body.updatedAt;
      }
      const data = services.oracleFreshness.recordUpdate(body.feed, updatedAt);
      res.json({ success: true, data, timestamp: new Date().toISOString() });
    } catch (error) {
      res.status(400).json({
        success: false,
        error: {
          code: 'VALIDATION_ERROR',
          message: error instanceof Error ? error.message : 'Invalid feed update',
        },
        timestamp: new Date().toISOString(),
      });
    }
  });

  const oracleMetadata = services.oracleMetadata ?? defaultOracleMetadataCache;

  router.get('/oracle-metadata/:feed', async (req: Request, res: Response) => {
    try {
      const feed = req.params.feed;
      const cachedHit = oracleMetadata.peek(feed) !== null;
      const data = await oracleMetadata.get(feed);
      if (!data) {
        res.status(404).json({
          success: false,
          error: { code: 'NOT_FOUND', message: `Metadata for feed ${feed} not found` },
          timestamp: new Date().toISOString(),
        });
        return;
      }
      res.json({
        success: true,
        data,
        cached: cachedHit,
        timestamp: new Date().toISOString(),
      });
    } catch (error) {
      res.status(400).json({
        success: false,
        error: {
          code: 'VALIDATION_ERROR',
          message: error instanceof Error ? error.message : 'Invalid feed identifier',
        },
        timestamp: new Date().toISOString(),
      });
    }
  });

  router.get('/metrics', async (_req: Request, res: Response) => {
    try {
      await services.indexerLag.collect();
    } catch (error) {
      logger.warn('indexer_lag_collection_failed', serializeError(error));
    }
    services.oracleFreshness.check();
    res
      .status(200)
      .type('text/plain; version=0.0.4; charset=utf-8')
      .send(services.indexerLag.prometheus() + services.oracleFreshness.prometheus());
  });

  return router;
}

export const observabilityRouter = createObservabilityRouter();
