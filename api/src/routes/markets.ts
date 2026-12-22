/**
 * Markets API Route (Issues #1420, #1432, #1436, #1437).
 *
 * GET  /api/markets?limit=&offset=&status=&sort=&order=
 *
 * Lists prediction markets one page at a time instead of returning every
 * market in a single response. Results are ordered by ascending market id by
 * default so pages are stable while new markets are appended.
 *
 * Status filtering (#1437):
 *   `status` accepts one or more statuses, either comma-separated
 *   (`status=open,settled`) or repeated (`status=open&status=settled`).
 *   `sort` (id|expiry|volume|title) and `order` (asc|desc) combine with the
 *   filter and pagination; totals always reflect the filtered set.
 *
 * Soft-deleted (cancelled) markets (#1436):
 *   Cancelling a market marks it with status `cancelled` and keeps the record,
 *   its audit trail and its links intact instead of deleting it. Cancelled
 *   markets are excluded from the default listing and are only visible to
 *   admins, who can list, restore, and inspect the audit history:
 *     GET  /api/markets/admin/cancelled
 *     GET  /api/markets/admin/audit
 *     POST /api/markets/:id/cancel
 *     POST /api/markets/:id/restore
 *
 * POST /api/markets
 *
 * Validates a market creation payload (Issue #1434) with the shared rules in
 * `services/market-validation.ts` and hands valid payloads, unchanged, to the
 * configured `MarketCreator`. Invalid payloads get a structured 400 with
 * field-level `details`. Until an on-chain creator is wired in, valid
 * payloads receive 501, mirroring the referral route.
 *
 * Idempotency (#1466, #1762):
 *   POST /api/markets enforces an `Idempotency-Key` header by default. Missing
 *   or blank keys fail with 400 `IDEMPOTENCY_KEY_REQUIRED`. The first request
 *   with a key executes normally and its response is stored keyed by
 *   `key + caller` for a TTL window; retries with the same key and payload
 *   replay the stored response (`Idempotency-Replayed: true`), a different
 *   payload under the same key is rejected with 409
 *   `IDEMPOTENCY_KEY_CONFLICT`, and concurrent duplicates get 409
 *   `IDEMPOTENCY_REQUEST_IN_PROGRESS`.
 *
 * Response envelope:
 *   {
 *     success: true,
 *     data: MarketSummary[],
 *     pagination: { total, limit, offset, count, hasMore, nextOffset, prevOffset },
 *     timestamp
 *   }
 */

import { Router, Request, Response, NextFunction } from 'express';
import { rateLimitMiddleware, strictRateLimitMiddleware } from '../middleware/rate-limit.js';
import { buildPageMeta, parseAdminPagination, parsePagination } from '../services/pagination.js';
import { logger } from '../lib/logger.js';
import { DisputeStore } from '../services/dispute-store.js';
import {
  defaultMarketCreationMonitor,
  MarketCreationMonitor,
} from '../services/market-creation-monitor.js';
import {
  MARKET_STATUSES,
  MarketListQuery,
  MarketStatus,
  parseMarketListQuery,
} from '../services/market-query.js';

const ADMIN_AUDIT_LOG_DEFAULT_LIMIT = 20;
const ADMIN_AUDIT_LOG_MAX_LIMIT = 100;

function parseDateFilter(value: unknown, name: string): Date | null {
  if (value === undefined || value === null || value === '') return null;
  if (typeof value !== 'string') return null;
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    throw new Error(`${name} must be a valid ISO date string`);
  }
  return date;
}
import { AuthContext, sharedAuthValidator } from '../middleware/auth.js';
import { withSpan } from '../middleware/tracing.js';
import {
  createIdempotencyMiddleware,
  IdempotencyStore,
} from '../middleware/idempotency.js';
import {
  CreateMarketRequest,
  MAX_OUTCOME_COUNT,
  MAX_OUTCOME_LENGTH,
  MAX_TITLE_LENGTH,
  MIN_OUTCOME_COUNT,
  validateCreateMarket,
} from '../services/market-validation.js';

export type { MarketStatus } from '../services/market-query.js';
export type {
  MarketListQuery,
  MarketSortField,
  SortOrder,
} from '../services/market-query.js';

export interface MarketSummary {
  id: number;
  title: string;
  outcomes: string[];
  status: MarketStatus;
  expiry: number;
  totalVolume: string;
  /** Optimistic concurrency version incremented on each mutation. */
  version?: number;
  /** ISO timestamp of the settlement or resolution. */
  settledAt?: string;
  /** ISO timestamp of the cancellation; only present on cancelled markets. */
  cancelledAt?: string;
  /** Actor that cancelled the market; only present on cancelled markets. */
  cancelledBy?: string;
  /** Optional reason supplied when the market was cancelled. */
  cancelReason?: string;
  /** ISO timestamp of the archive action; only present on archived markets. */
  archivedAt?: string;
  /** Actor that archived the market; only present on archived markets. */
  archivedBy?: string;
}

export type MarketTradeSide = 'buy' | 'sell';

export interface MarketTradeRecord {
  tradeId: string;
  marketId: number;
  userAddress: string;
  side: MarketTradeSide;
  outcome: string;
  amount: string;
  price: string;
  /** Unix timestamp in seconds. */
  timestamp: number;
  transactionHash: string;
}

export interface TradeExportFilters {
  from?: number;
  to?: number;
  side?: MarketTradeSide;
}

/** Trade source must scope its query to both the requested market and caller, newest first. */
export interface TradeHistorySource {
  listTrades(
    marketId: number,
    userAddress: string,
    filters: TradeExportFilters
  ): Promise<MarketTradeRecord[]>;
}

export class TradeHistoryNotConfiguredError extends Error {
  constructor() {
    super('Market trade history source is not configured');
    this.name = 'TradeHistoryNotConfiguredError';
  }
}

/** Explicit unavailable source used until an indexer/store is wired by the deployment. */
export class UnconfiguredTradeHistorySource implements TradeHistorySource {
  async listTrades(): Promise<MarketTradeRecord[]> {
    throw new TradeHistoryNotConfiguredError();
  }
}

/** In-memory source for development and tests; production should inject an indexed source. */
export class InMemoryTradeHistorySource implements TradeHistorySource {
  private trades: MarketTradeRecord[];

  constructor(trades: MarketTradeRecord[] = []) {
    this.trades = [...trades];
  }

  setTrades(trades: MarketTradeRecord[]): void {
    this.trades = [...trades];
  }

  async listTrades(
    marketId: number,
    userAddress: string,
    filters: TradeExportFilters
  ): Promise<MarketTradeRecord[]> {
    return this.trades
      .filter((trade) => {
        const timestampMs = trade.timestamp * 1000;
        return (
          trade.marketId === marketId &&
          trade.userAddress === userAddress &&
          (!filters.side || trade.side === filters.side) &&
          (filters.from === undefined || timestampMs >= filters.from) &&
          (filters.to === undefined || timestampMs <= filters.to)
        );
      })
      .sort((a, b) => b.timestamp - a.timestamp);
  }
}

export interface MarketMetrics {
  totalMarkets: number;
  openMarkets: number;
  settledMarkets: number;
  voidedMarkets: number;
  cancelledMarkets: number;
  archivedMarkets: number;
  totalVolume: string;
  topMarketsByVolume: MarketSummary[];
  topMarketsByParticipants: Array<MarketSummary & { participantCount?: number }>;
}

/**
 * One entry in a market's audit trail. Every cancellation and restoration is
 * recorded so history survives soft deletion and can be reviewed later.
 */
export interface MarketAuditEntry {
  id: number;
  marketId: number;
  action: 'cancelled' | 'restored';
  /** Subject address when known, otherwise the literal `admin`. */
  actor: string;
  reason?: string;
  fromStatus: MarketStatus;
  toStatus: MarketStatus;
  timestamp: string;
}

export interface MarketUpdateInput {
  title?: string;
  outcomes?: string[];
  expiry?: number;
  status?: MarketStatus;
  totalVolume?: string;
  settledAt?: string;
}

export class OptimisticLockError extends Error {
  constructor(
    public readonly marketId: number,
    public readonly expectedVersion: number,
    public readonly actualVersion: number
  ) {
    super(
      `Market ${marketId} version conflict: expected ${expectedVersion}, actual ${actualVersion}`
    );
    this.name = 'OptimisticLockError';
  }
}

/**
 * Backing store for the market list. Implementations must return markets in
 * a stable order (ascending `id` by default) so offsets map to the same items
 * between requests, and must treat `cancel` as a status change rather than a
 * row removal.
 */
export interface MarketSource {
  /** Number of markets matching `query` (cancelled markets excluded by default). */
  count(query?: MarketListQuery): Promise<number>;
  /** One page of markets matching `query`, ordered by `query` (id ascending by default). */
  list(offset: number, limit: number, query?: MarketListQuery): Promise<MarketSummary[]>;
  /** Single market by id, including soft-deleted ones. */
  get?(id: number): Promise<MarketSummary | null>;
  getMetrics?(): Promise<MarketMetrics>;
  invalidateCache?(): void;
  /** Update market fields only when the stored version matches `expectedVersion`. */
  update?(
    id: number,
    patch: MarketUpdateInput,
    expectedVersion: number
  ): Promise<MarketSummary | null>;
  /** Soft-delete: mark `cancelled`, keep the record, append an audit entry. */
  cancel?(
    id: number,
    actor: string,
    reason?: string,
    expectedVersion?: number
  ): Promise<MarketSummary | null>;
  /** Restore a cancelled market to the status it had before cancellation. */
  restore?(id: number, actor: string, expectedVersion?: number): Promise<MarketSummary | null>;
  /** Archive resolved markets older than the configured retention window. */
  archiveResolvedOlderThan?(windowMs: number): Promise<number>;
  /** Cancellation/restoration history, newest first, optionally for one market. */
  getAuditLog?(marketId?: number): Promise<MarketAuditEntry[]>;
}

interface CacheEntry<T> {
  data: T;
  expiresAt: number;
}

const DEFAULT_QUERY: MarketListQuery = { sortBy: 'id', order: 'asc' };

/** Maximum length of a cancellation reason, mirroring the contract's limit. */
export const MAX_CANCEL_REASON_LENGTH = 256;

/** In-memory source; keeps markets sorted by id with optional TTL-based caching. */
export class InMemoryMarketSource implements MarketSource {
  private markets: MarketSummary[];
  private audit: MarketAuditEntry[] = [];
  private nextAuditId = 1;
  private cache: Map<string, CacheEntry<any>> = new Map();
  private cacheTtlMs: number;

  constructor(markets: MarketSummary[] = [], cacheTtlMs: number = 300000) {
    this.markets = [...markets].sort((a, b) => a.id - b.id);
    this.cacheTtlMs = cacheTtlMs;
  }

  public setMarkets(markets: MarketSummary[]): void {
    this.markets = [...markets].sort((a, b) => a.id - b.id);
    // The replaced dataset has no history; keeping stale entries would
    // attribute actions to market ids that now mean something else.
    this.audit = [];
    this.invalidateCache();
  }

  public invalidateCache(): void {
    this.cache.clear();
  }

  private isCacheValid<T>(key: string): boolean {
    const entry = this.cache.get(key);
    if (!entry) return false;
    return Date.now() < entry.expiresAt;
  }

  private getFromCache<T>(key: string): T | null {
    if (!this.isCacheValid(key)) {
      this.cache.delete(key);
      return null;
    }
    return this.cache.get(key)?.data as T;
  }

  private setCache<T>(key: string, data: T): void {
    this.cache.set(key, {
      data,
      expiresAt: Date.now() + this.cacheTtlMs,
    });
  }

  private clone(market: MarketSummary): MarketSummary {
    return { ...market, outcomes: [...market.outcomes] };
  }

  /**
   * Visibility + status filter. Without an explicit `statuses` list every
   * non-cancelled market matches, so soft-deleted markets stay hidden from
   * default listings.
   */
  private matchesQuery(market: MarketSummary, query?: MarketListQuery): boolean {
    if (query?.statuses && query.statuses.length > 0) {
      return query.statuses.includes(market.status);
    }
    return market.status !== 'cancelled' && market.status !== 'archived';
  }

  private compareVolume(a: string, b: string): number {
    let aValue: bigint;
    let bValue: bigint;
    try {
      aValue = BigInt(a || '0');
    } catch {
      aValue = BigInt(0);
    }
    try {
      bValue = BigInt(b || '0');
    } catch {
      bValue = BigInt(0);
    }
    if (aValue === bValue) return 0;
    return aValue < bValue ? -1 : 1;
  }

  /** Sort a filtered list; id ascending always breaks ties for stable pages. */
  private sortMarkets(markets: MarketSummary[], query: MarketListQuery): MarketSummary[] {
    const direction = query.order === 'desc' ? -1 : 1;
    return [...markets].sort((a, b) => {
      let primary: number;
      switch (query.sortBy) {
        case 'expiry':
          primary = a.expiry - b.expiry;
          break;
        case 'volume':
          primary = this.compareVolume(a.totalVolume, b.totalVolume);
          break;
        case 'title':
          primary = a.title.localeCompare(b.title);
          break;
        default:
          primary = a.id - b.id;
      }
      if (primary !== 0) return primary * direction;
      return a.id - b.id;
    });
  }

  public async count(query?: MarketListQuery): Promise<number> {
    return withSpan('db.markets.count', async () => {
      return this.markets.filter((market) => this.matchesQuery(market, query)).length;
    });
  }

  public async list(
    offset: number,
    limit: number,
    query: MarketListQuery = DEFAULT_QUERY
  ): Promise<MarketSummary[]> {
    return withSpan('db.markets.list', async () => {
      const filtered = this.markets.filter((market) => this.matchesQuery(market, query));
      return this.sortMarkets(filtered, query)
        .slice(offset, offset + limit)
        .map((market) => this.clone(market));
    });
  }

  public async get(id: number): Promise<MarketSummary | null> {
    return withSpan('db.markets.get', async () => {
      const market = this.markets.find((candidate) => candidate.id === id);
      return market ? this.clone(market) : null;
    });
  }

  private currentVersion(market: MarketSummary): number {
    return market.version ?? 1;
  }

  private assertExpectedVersion(market: MarketSummary, expectedVersion: number): number {
    const actualVersion = this.currentVersion(market);
    if (actualVersion !== expectedVersion) {
      throw new OptimisticLockError(market.id, expectedVersion, actualVersion);
    }
    return actualVersion;
  }

  public async update(
    id: number,
    patch: MarketUpdateInput,
    expectedVersion: number
  ): Promise<MarketSummary | null> {
    return withSpan('db.markets.update', async () => {
      const market = this.markets.find((candidate) => candidate.id === id);
      if (!market) return null;

      const actualVersion = this.assertExpectedVersion(market, expectedVersion);
      if (patch.title !== undefined) market.title = patch.title;
      if (patch.outcomes !== undefined) market.outcomes = [...patch.outcomes];
      if (patch.expiry !== undefined) market.expiry = patch.expiry;
      if (patch.status !== undefined) market.status = patch.status;
      if (patch.totalVolume !== undefined) market.totalVolume = patch.totalVolume;
      if (patch.settledAt !== undefined) market.settledAt = patch.settledAt;
      market.version = actualVersion + 1;

      this.invalidateCache();
      return this.clone(market);
    });
  }

  public async cancel(
    id: number,
    actor: string,
    reason?: string,
    expectedVersion?: number
  ): Promise<MarketSummary | null> {
    return withSpan('db.markets.cancel', async () => {
      const market = this.markets.find((candidate) => candidate.id === id);
      if (!market) return null;

      if (expectedVersion !== undefined) {
        this.assertExpectedVersion(market, expectedVersion);
      }

      // Idempotent: cancelling an already-cancelled market neither rewrites the
      // record nor appends a duplicate audit entry.
      if (market.status === 'cancelled') return this.clone(market);

      const fromStatus = market.status;
      market.status = 'cancelled';
      market.cancelledAt = new Date().toISOString();
      market.cancelledBy = actor;
      if (reason !== undefined) market.cancelReason = reason;
      market.version = this.currentVersion(market) + 1;

      this.audit.push({
        id: this.nextAuditId++,
        marketId: id,
        action: 'cancelled',
        actor,
        ...(reason !== undefined ? { reason } : {}),
        fromStatus,
        toStatus: 'cancelled',
        timestamp: market.cancelledAt,
      });
      this.invalidateCache();
      return this.clone(market);
    });
  }

  /** Status the market had before it was cancelled, from the audit trail. */
  private statusBeforeCancel(id: number): MarketStatus {
    for (let i = this.audit.length - 1; i >= 0; i -= 1) {
      const entry = this.audit[i];
      if (entry.marketId === id && entry.action === 'cancelled') return entry.fromStatus;
    }
    return 'open';
  }

  public async restore(
    id: number,
    actor: string,
    expectedVersion?: number
  ): Promise<MarketSummary | null> {
    return withSpan('db.markets.restore', async () => {
      const market = this.markets.find((candidate) => candidate.id === id);
      if (!market) return null;

      if (expectedVersion !== undefined) {
        this.assertExpectedVersion(market, expectedVersion);
      }

      if (market.status !== 'cancelled') return this.clone(market);

      const restoredStatus = this.statusBeforeCancel(id);
      market.status = restoredStatus;
      delete market.cancelledAt;
      delete market.cancelledBy;
      delete market.cancelReason;
      market.version = this.currentVersion(market) + 1;

      this.audit.push({
        id: this.nextAuditId++,
        marketId: id,
        action: 'restored',
        actor,
        fromStatus: 'cancelled',
        toStatus: restoredStatus,
        timestamp: new Date().toISOString(),
      });
      this.invalidateCache();
      return this.clone(market);
    });
  }

  public async archiveResolvedOlderThan(windowMs: number): Promise<number> {
    return withSpan('db.markets.archiveResolvedOlderThan', async () => {
      const cutoff = Date.now() - windowMs;
      let archivedCount = 0;

      for (const market of this.markets) {
        if (market.status !== 'settled' && market.status !== 'voided') {
          continue;
        }
        if (!market.settledAt) {
          continue;
        }

        const resolvedAt = Date.parse(market.settledAt);
        if (Number.isNaN(resolvedAt) || resolvedAt >= cutoff) {
          continue;
        }

        market.status = 'archived';
        market.archivedAt = new Date().toISOString();
        market.archivedBy = 'system';
        market.version = this.currentVersion(market) + 1;
        archivedCount += 1;
      }

      if (archivedCount > 0) {
        this.invalidateCache();
      }

      return archivedCount;
    });
  }

  public async getAuditLog(marketId?: number): Promise<MarketAuditEntry[]> {
    return withSpan('db.markets.getAuditLog', async () => {
      return this.audit
        .filter((entry) => marketId === undefined || entry.marketId === marketId)
        .map((entry) => ({ ...entry }))
        .reverse();
    });
  }

  public async getMetrics(): Promise<MarketMetrics> {
    return withSpan('db.markets.getMetrics', async () => {
      const cacheKey = 'metrics';
      const cached = this.getFromCache<MarketMetrics>(cacheKey);
      if (cached) return cached;

      const metrics: MarketMetrics = {
        totalMarkets: this.markets.length,
        openMarkets: this.markets.filter((m) => m.status === 'open').length,
        settledMarkets: this.markets.filter((m) => m.status === 'settled').length,
        voidedMarkets: this.markets.filter((m) => m.status === 'voided').length,
        cancelledMarkets: this.markets.filter((m) => m.status === 'cancelled').length,
        archivedMarkets: this.markets.filter((m) => m.status === 'archived').length,
        totalVolume: this.markets
          .reduce((sum, m) => sum + BigInt(m.totalVolume || '0'), BigInt(0))
          .toString(),
        topMarketsByVolume: [...this.markets]
          .sort((a, b) => this.compareVolume(b.totalVolume, a.totalVolume))
          .slice(0, 10),
        topMarketsByParticipants: [...this.markets].slice(0, 10),
      };

      this.setCache(cacheKey, metrics);
      return metrics;
    });
  }
}

/** Submits a validated market creation request and returns the created market. */
export type MarketCreator = (req: CreateMarketRequest) => Promise<MarketSummary>;

export const defaultMarketSource = new InMemoryMarketSource();
export const defaultTradeHistorySource = new UnconfiguredTradeHistorySource();
export const defaultDisputeStore = new DisputeStore();

export interface MarketsRouterOptions {
  /** Store backing the `Idempotency-Key` header on POST /. */
  idempotencyStore?: IdempotencyStore;
  /** Require `Idempotency-Key` header on POST / (default true). */
  requireIdempotencyKey?: boolean;
  /** Records failed on-chain creation attempts (#1664). */
  creationMonitor?: MarketCreationMonitor;
  /** Indexed pool dispute status & history store (#1861). */
  disputeStore?: DisputeStore;
}

function isTradeHistorySource(value: unknown): value is TradeHistorySource {
  return (
    typeof value === 'object' &&
    value !== null &&
    typeof (value as TradeHistorySource).listTrades === 'function'
  );
}

export function createMarketsRouter(
  source: MarketSource = defaultMarketSource,
  creator?: MarketCreator,
  tradeHistoryOrOptions?: TradeHistorySource | MarketsRouterOptions,
  options: MarketsRouterOptions = {}
): Router {
  const tradeHistory = isTradeHistorySource(tradeHistoryOrOptions)
    ? tradeHistoryOrOptions
    : defaultTradeHistorySource;
  const routerOptions = isTradeHistorySource(tradeHistoryOrOptions)
    ? options
    : (tradeHistoryOrOptions ?? {});

  const router = Router();
  const idempotency = createIdempotencyMiddleware({
    store: routerOptions.idempotencyStore,
    requireKey: routerOptions.requireIdempotencyKey ?? true,
  });
  const creationMonitor = routerOptions.creationMonitor ?? defaultMarketCreationMonitor;
  const disputeStore = routerOptions.disputeStore ?? defaultDisputeStore;
  router.use(rateLimitMiddleware);

  router.get('/:id/trades/export', async (req: Request, res: Response, next: NextFunction) => {
    const auth = authenticate(req);
    if (!auth.subjectAddress) {
      sendError(res, 401, 'UNAUTHORIZED', 'A user API key bound to a Stellar address is required');
      return;
    }

    const parsedId = parseMarketId(req.params.id);
    if (!parsedId.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'id must be a positive integer');
      return;
    }

    const parsedFilters = parseTradeExportFilters(req.query as Record<string, unknown>);
    const parsedPage = parsePagination(req.query as Record<string, unknown>, {
      limit: 100,
      maxLimit: 1000,
    });
    if (!parsedFilters.ok || !parsedPage.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'Invalid trade export query parameters', [
        ...(parsedFilters.ok ? [] : parsedFilters.errors),
        ...(parsedPage.ok ? [] : parsedPage.errors),
      ]);
      return;
    }

    try {
      if (source.get && !(await source.get(parsedId.id))) {
        sendError(res, 404, 'NOT_FOUND', `Market ${parsedId.id} not found`);
        return;
      }

      const trades = await tradeHistory.listTrades(
        parsedId.id,
        auth.subjectAddress,
        parsedFilters.filters
      );
      const page = parsedPage.params;
      const rows = trades
        // Defense in depth: do not trust a data source to enforce caller scoping.
        .filter(
          (trade) =>
            trade.marketId === parsedId.id &&
            trade.userAddress === auth.subjectAddress &&
            (!parsedFilters.filters.side || trade.side === parsedFilters.filters.side) &&
            (parsedFilters.filters.from === undefined ||
              trade.timestamp * 1000 >= parsedFilters.filters.from) &&
            (parsedFilters.filters.to === undefined ||
              trade.timestamp * 1000 <= parsedFilters.filters.to)
        )
        .slice(page.offset, page.offset + page.limit);
      const timestampedRows = rows.map((trade) => {
        const timestamp = new Date(trade.timestamp * 1000);
        if (!Number.isFinite(timestamp.getTime())) {
          throw new Error(`Trade source returned an invalid timestamp for trade ${trade.tradeId}`);
        }
        return { trade, timestamp: timestamp.toISOString() };
      });

      res.status(200);
      res.setHeader('Content-Type', 'text/csv; charset=utf-8');
      res.setHeader(
        'Content-Disposition',
        `attachment; filename="market-${parsedId.id}-trades.csv"`
      );
      res.setHeader('Cache-Control', 'private, no-store');
      res.setHeader('X-Content-Type-Options', 'nosniff');
      res.write('trade_id,market_id,user_address,side,outcome,amount,price,timestamp,tx_hash\r\n');
      for (const { trade, timestamp } of timestampedRows) {
        const fields: Array<string | number> = [
          trade.tradeId,
          trade.marketId,
          trade.userAddress,
          trade.side,
          trade.outcome,
          trade.amount,
          trade.price,
          timestamp,
          trade.transactionHash,
        ];
        res.write(`${fields.map(escapeCsvField).join(',')}\r\n`);
      }
      res.end();
    } catch (err) {
      if (err instanceof TradeHistoryNotConfiguredError) {
        sendError(res, 503, 'TRADE_HISTORY_UNAVAILABLE', err.message);
        return;
      }
      next(err);
    }
  });

  router.get('/', async (req: Request, res: Response, next: NextFunction) => {
    const parsedPage = parsePagination(req.query as Record<string, unknown>);
    const parsedQuery = parseMarketListQuery(req.query as Record<string, unknown>);

    if (!parsedPage.ok || !parsedQuery.ok) {
      const details = [
        ...(parsedPage.ok ? [] : parsedPage.errors),
        ...(parsedQuery.ok ? [] : parsedQuery.errors),
      ];
      sendError(res, 400, 'VALIDATION_ERROR', 'Invalid market query parameters', details);
      return;
    }

    const query = parsedQuery.params;
    const auth = authenticate(req);

    // Cancelled markets are admin-only. Non-admins may filter among the
    // visible statuses, but requesting the soft-deleted set is refused
    // outright rather than silently returning an empty page.
    if (query.statuses?.includes('cancelled') && auth.role !== 'Admin') {
      sendError(
        res,
        403,
        'FORBIDDEN',
        'Admin access required to include cancelled markets'
      );
      return;
    }

    try {
      const { params } = parsedPage;
      const total = await source.count(query);
      const data =
        params.offset < total ? await source.list(params.offset, params.limit, query) : [];
      res.json({
        success: true,
        data,
        pagination: buildPageMeta(total, params, data.length),
        timestamp: new Date().toISOString(),
      });
    } catch (err) {
      next(err);
    }
  });

  // Admin-only: failed on-chain market creation attempts and alert state
  // (#1664). Records hold non-sensitive metadata only.
  router.get('/admin/creation-failures', (req: Request, res: Response) => {
    const auth = authenticate(req);
    if (auth.role !== 'Admin') {
      sendError(res, 403, 'FORBIDDEN', 'Admin access required');
      return;
    }

    const parsedPage = parseAdminPagination(req.query as Record<string, unknown>, {
      limit: 20,
      maxLimit: 50,
    });
    if (!parsedPage.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'Invalid pagination parameters', parsedPage.errors);
      return;
    }

    const { params } = parsedPage;
    const stats = creationMonitor.stats();
    const recent =
      params.offset < stats.recent.length
        ? stats.recent.slice(params.offset, params.offset + params.limit)
        : [];

    res.json({
      success: true,
      data: {
        ...stats,
        recent,
      },
      pagination: buildPageMeta(stats.recent.length, params, recent.length),
      timestamp: new Date().toISOString(),
    });
  });

  // Admin-only metrics endpoint (#1432)
  router.get('/admin/metrics', async (req: Request, res: Response, next: NextFunction) => {
    const auth = authenticate(req);
    if (auth.role !== 'Admin') {
      sendError(res, 403, 'FORBIDDEN', 'Admin access required');
      return;
    }

    try {
      const metrics = source.getMetrics ? await source.getMetrics() : {
        totalMarkets: await source.count(),
        openMarkets: 0,
        settledMarkets: 0,
        voidedMarkets: 0,
        cancelledMarkets: 0,
        archivedMarkets: 0,
        totalVolume: '0',
        topMarketsByVolume: [],
        topMarketsByParticipants: [],
      };

      res.json({
        success: true,
        data: metrics,
        timestamp: new Date().toISOString(),
      });
    } catch (err) {
      next(err);
    }
  });

  // Admin-only: soft-deleted markets, with the same sort/pagination controls
  // as the public listing (#1436).
  router.get(
    '/admin/cancelled',
    async (req: Request, res: Response, next: NextFunction) => {
      const auth = authenticate(req);
      if (auth.role !== 'Admin') {
        sendError(res, 403, 'FORBIDDEN', 'Admin access required');
        return;
      }

      const parsedPage = parseAdminPagination(req.query as Record<string, unknown>);
      const parsedQuery = parseMarketListQuery(req.query as Record<string, unknown>);
      if (!parsedPage.ok || !parsedQuery.ok) {
        const details = [
          ...(parsedPage.ok ? [] : parsedPage.errors),
          ...(parsedQuery.ok ? [] : parsedQuery.errors),
        ];
        sendError(res, 400, 'VALIDATION_ERROR', 'Invalid market query parameters', details);
        return;
      }

      try {
        const { params } = parsedPage;
        const query: MarketListQuery = {
          ...parsedQuery.params,
          statuses: ['cancelled'],
        };
        const total = await source.count(query);
        const data =
          params.offset < total ? await source.list(params.offset, params.limit, query) : [];
        res.json({
          success: true,
          data,
          pagination: buildPageMeta(total, params, data.length),
          timestamp: new Date().toISOString(),
        });
      } catch (err) {
        next(err);
      }
    }
  );

  // Admin-only: cancellation/restoration history (#1436).
  router.get('/admin/audit', async (req: Request, res: Response, next: NextFunction) => {
    const auth = authenticate(req);
    if (auth.role !== 'Admin') {
      sendError(res, 403, 'FORBIDDEN', 'Admin access required');
      return;
    }

    const parsedPage = parseAdminPagination(req.query as Record<string, unknown>, {
      limit: ADMIN_AUDIT_LOG_DEFAULT_LIMIT,
      maxLimit: ADMIN_AUDIT_LOG_MAX_LIMIT,
      disallowCursorWithOffset: true,
    });
    if (!parsedPage.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'Invalid pagination parameters', parsedPage.errors);
      return;
    }

    let marketId: number | undefined;
    if (req.query.marketId !== undefined) {
      const raw = req.query.marketId;
      if (typeof raw !== 'string' || !/^\d+$/.test(raw)) {
        sendError(res, 400, 'VALIDATION_ERROR', 'marketId must be a non-negative integer');
        return;
      }
      marketId = Number(raw);
    }

    let actor: string | undefined;
    if (req.query.actor !== undefined) {
      const raw = req.query.actor;
      if (typeof raw !== 'string' || raw.trim() === '') {
        sendError(res, 400, 'VALIDATION_ERROR', 'actor must be a non-empty string');
        return;
      }
      actor = raw.trim();
    }

    let action: 'cancelled' | 'restored' | undefined;
    if (req.query.action !== undefined) {
      const raw = req.query.action;
      if (typeof raw !== 'string') {
        sendError(res, 400, 'VALIDATION_ERROR', 'action must be cancelled or restored');
        return;
      }
      const normalized = raw.toLowerCase();
      if (normalized !== 'cancelled' && normalized !== 'restored') {
        sendError(res, 400, 'VALIDATION_ERROR', 'action must be cancelled or restored');
        return;
      }
      action = normalized;
    }

    let fromDate: Date | null = null;
    let toDate: Date | null = null;
    try {
      fromDate = parseDateFilter(req.query.from, 'from');
      toDate = parseDateFilter(req.query.to, 'to');
    } catch (error: any) {
      sendError(res, 400, 'VALIDATION_ERROR', error.message);
      return;
    }

    let cursorId: number | undefined;
    if (req.query.cursor !== undefined) {
      const raw = req.query.cursor;
      if (typeof raw !== 'string' || !/^\d+$/.test(raw)) {
        sendError(res, 400, 'VALIDATION_ERROR', 'cursor must be a non-negative integer');
        return;
      }
      cursorId = Number(raw);
    }

    try {
      const { params } = parsedPage;
      const entries = source.getAuditLog
        ? await source.getAuditLog(marketId)
        : [];

      const filteredEntries = entries.filter((entry) => {
        if (actor && !entry.actor.toLowerCase().includes(actor.toLowerCase())) return false;
        if (action && entry.action !== action) return false;
        if (fromDate && new Date(entry.timestamp).getTime() < fromDate.getTime()) return false;
        if (toDate && new Date(entry.timestamp).getTime() > toDate.getTime()) return false;
        return true;
      });

      let cursorOffset = params.offset;
      if (cursorId !== undefined) {
        const foundIndex = filteredEntries.findIndex((entry) => entry.id === cursorId);
        cursorOffset = foundIndex === -1 ? filteredEntries.length : foundIndex + 1;
      }
      const page =
        cursorOffset < filteredEntries.length
          ? filteredEntries.slice(cursorOffset, cursorOffset + params.limit)
          : [];
      const nextCursor = cursorOffset + page.length < filteredEntries.length ? String(page[page.length - 1]?.id ?? '') : null;
      const prevCursor = cursorId === undefined ? null : String(filteredEntries[Math.max(0, cursorOffset - params.limit)]?.id ?? null);

      res.json({
        success: true,
        data: page,
        pagination: {
          ...buildPageMeta(filteredEntries.length, { ...params, offset: cursorOffset }, page.length),
          nextCursor,
          prevCursor,
          cursor: cursorId !== undefined ? String(cursorId) : null,
        },
        timestamp: new Date().toISOString(),
      });
    } catch (err) {
      next(err);
    }
  });

  router.post('/admin/archive-resolved', strictRateLimitMiddleware, async (req: Request, res: Response, next: NextFunction) => {
    const auth = authenticate(req);
    if (auth.role !== 'Admin') {
      sendError(res, 403, 'FORBIDDEN', 'Admin access required');
      return;
    }

    if (!source.archiveResolvedOlderThan) {
      sendError(res, 501, 'NOT_IMPLEMENTED', 'This market source does not support archiving');
      return;
    }

    const body = (req.body ?? {}) as Record<string, unknown>;
    const suppliedWindowDays = body.windowDays === undefined ? undefined : parsePositiveInteger(body.windowDays);
    if (body.windowDays !== undefined && suppliedWindowDays === null) {
      sendError(res, 400, 'VALIDATION_ERROR', 'windowDays must be a positive integer');
      return;
    }

    const windowDays = suppliedWindowDays ?? loadArchiveWindowDays();

    try {
      const archivedCount = await source.archiveResolvedOlderThan(archiveWindowMs(windowDays));
      logger.info('markets_archived', { archivedCount, windowDays });
      res.json({
        success: true,
        data: { archivedCount, windowDays },
        timestamp: new Date().toISOString(),
      });
    } catch (err) {
      next(err);
    }
  });

  // Pool detail with indexed dispute status & history (#1861).
  router.get('/:id', async (req: Request, res: Response, next: NextFunction) => {
    const parsedId = parseMarketId(req.params.id);
    if (!parsedId.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'id must be a positive integer');
      return;
    }

    try {
      const market = source.get ? await source.get(parsedId.id) : null;
      if (!market) {
        sendError(res, 404, 'NOT_FOUND', `Market ${parsedId.id} not found`);
        return;
      }

      const auth = authenticate(req);
      if (market.status === 'cancelled' && auth.role !== 'Admin') {
        sendError(res, 404, 'NOT_FOUND', `Market ${parsedId.id} not found`);
        return;
      }

      const disputeSummary = disputeStore.getSummary(parsedId.id);
      res.json({
        success: true,
        data: {
          ...market,
          ...disputeSummary,
        },
        timestamp: new Date().toISOString(),
      });
    } catch (err) {
      next(err);
    }
  });

  router.get('/:id/disputes', async (req: Request, res: Response, next: NextFunction) => {
    const parsedId = parseMarketId(req.params.id);
    if (!parsedId.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'id must be a positive integer');
      return;
    }

    try {
      const market = source.get ? await source.get(parsedId.id) : null;
      if (!market) {
        sendError(res, 404, 'NOT_FOUND', `Market ${parsedId.id} not found`);
        return;
      }

      res.json({
        success: true,
        data: {
          poolId: parsedId.id,
          ...disputeStore.getSummary(parsedId.id),
        },
        timestamp: new Date().toISOString(),
      });
    } catch (err) {
      next(err);
    }
  });

  // Update a market with optimistic locking via version / If-Match.
  router.patch('/:id', strictRateLimitMiddleware, async (req: Request, res: Response, next: NextFunction) => {
    const auth = authenticate(req);
    if (auth.role !== 'Admin') {
      sendError(res, 403, 'FORBIDDEN', 'Admin access required');
      return;
    }

    const parsedId = parseMarketId(req.params.id);
    if (!parsedId.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'id must be a positive integer');
      return;
    }

    const expectedVersion = parseExpectedVersion(req);
    if (!expectedVersion.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', expectedVersion.message);
      return;
    }
    if (expectedVersion.version === undefined) {
      sendError(
        res,
        400,
        'VALIDATION_ERROR',
        'version or If-Match header is required for optimistic locking'
      );
      return;
    }

    const validation = validateMarketUpdate(req.body);
    if (!validation.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'Invalid market update request', validation.errors);
      return;
    }

    if (!source.update) {
      sendError(res, 501, 'NOT_IMPLEMENTED', 'This market source does not support updates');
      return;
    }

    try {
      const updated = await source.update(
        parsedId.id,
        validation.value,
        expectedVersion.version
      );
      if (!updated) {
        sendError(res, 404, 'NOT_FOUND', `Market ${parsedId.id} not found`);
        return;
      }
      if (updated.version !== undefined) {
        res.setHeader('ETag', `"${updated.version}"`);
      }
      res.json({ success: true, data: updated, timestamp: new Date().toISOString() });
    } catch (err) {
      if (err instanceof OptimisticLockError) {
        sendError(res, 409, 'VERSION_CONFLICT', err.message, {
          expectedVersion: err.expectedVersion,
          actualVersion: err.actualVersion,
        });
        return;
      }
      next(err);
    }
  });

  // Soft-delete (cancel) a market without removing the record (#1436).
  router.post('/:id/cancel', strictRateLimitMiddleware, async (req: Request, res: Response, next: NextFunction) => {
    const auth = authenticate(req);
    if (auth.role !== 'Admin') {
      sendError(res, 403, 'FORBIDDEN', 'Admin access required');
      return;
    }

    const parsedId = parseMarketId(req.params.id);
    if (!parsedId.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'id must be a positive integer');
      return;
    }

    const expectedVersion = parseExpectedVersion(req);
    if (!expectedVersion.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', expectedVersion.message);
      return;
    }

    const body = (req.body ?? {}) as Record<string, unknown>;
    const reason = body.reason;
    if (reason !== undefined && typeof reason !== 'string') {
      sendError(res, 400, 'VALIDATION_ERROR', 'reason must be a string');
      return;
    }
    if (typeof reason === 'string' && reason.length > MAX_CANCEL_REASON_LENGTH) {
      sendError(
        res,
        400,
        'VALIDATION_ERROR',
        `reason must be at most ${MAX_CANCEL_REASON_LENGTH} characters`
      );
      return;
    }

    if (!source.cancel) {
      sendError(res, 501, 'NOT_IMPLEMENTED', 'This market source does not support cancellation');
      return;
    }

    try {
      const market = await source.cancel(
        parsedId.id,
        auditActor(auth),
        reason,
        expectedVersion.version
      );
      if (!market) {
        sendError(res, 404, 'NOT_FOUND', `Market ${parsedId.id} not found`);
        return;
      }
      res.json({ success: true, data: market, timestamp: new Date().toISOString() });
    } catch (err) {
      if (err instanceof OptimisticLockError) {
        sendError(res, 409, 'VERSION_CONFLICT', err.message, {
          expectedVersion: err.expectedVersion,
          actualVersion: err.actualVersion,
        });
        return;
      }
      next(err);
    }
  });

  // Restore a soft-deleted market (#1436).
  router.post('/:id/restore', strictRateLimitMiddleware, async (req: Request, res: Response, next: NextFunction) => {
    const auth = authenticate(req);
    if (auth.role !== 'Admin') {
      sendError(res, 403, 'FORBIDDEN', 'Admin access required');
      return;
    }

    const parsedId = parseMarketId(req.params.id);
    if (!parsedId.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'id must be a positive integer');
      return;
    }

    const expectedVersion = parseExpectedVersion(req);
    if (!expectedVersion.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', expectedVersion.message);
      return;
    }

    if (!source.restore || !source.get) {
      sendError(res, 501, 'NOT_IMPLEMENTED', 'This market source does not support restoration');
      return;
    }

    try {
      const existing = await source.get(parsedId.id);
      if (!existing) {
        sendError(res, 404, 'NOT_FOUND', `Market ${parsedId.id} not found`);
        return;
      }
      if (existing.status !== 'cancelled') {
        sendError(res, 409, 'NOT_CANCELLED', `Market ${parsedId.id} is not cancelled`);
        return;
      }

      const market = await source.restore(
        parsedId.id,
        auditActor(auth),
        expectedVersion.version
      );
      res.json({ success: true, data: market, timestamp: new Date().toISOString() });
    } catch (err) {
      if (err instanceof OptimisticLockError) {
        sendError(res, 409, 'VERSION_CONFLICT', err.message, {
          expectedVersion: err.expectedVersion,
          actualVersion: err.actualVersion,
        });
        return;
      }
      next(err);
    }
  });

  router.post('/', strictRateLimitMiddleware, idempotency, async (req: Request, res: Response, next: NextFunction) => {
    const validation = validateCreateMarket(req.body);
    if (!validation.ok) {
      sendError(res, 400, 'VALIDATION_ERROR', 'Invalid market creation request', validation.errors);
      return;
    }

    if (!creator) {
      sendError(res, 501, 'NOT_IMPLEMENTED', 'On-chain market creation is not configured');
      return;
    }

    try {
      const created = await withSpan('contract.create_market', () => creator(validation.value));
      res.status(201).json({
        success: true,
        data: created,
        timestamp: new Date().toISOString(),
      });
    } catch (err) {
      creationMonitor.recordFailure(validation.value, err);
      next(err);
    }
  });

  return router;
}

function sendError(
  res: Response,
  status: number,
  code: string,
  message: string,
  details?: unknown
): void {
  res.status(status).json({
    success: false,
    error: {
      code,
      message,
      ...(details !== undefined ? { details } : {}),
    },
    timestamp: new Date().toISOString(),
  });
}

function parseTradeExportFilters(
  query: Record<string, unknown>
): { ok: true; filters: TradeExportFilters } | { ok: false; errors: string[] } {
  const errors: string[] = [];
  const filters: TradeExportFilters = {};

  for (const [name, endOfDate, key] of [
    ['from', false, 'from'],
    ['to', true, 'to'],
  ] as const) {
    const raw = query[name];
    if (raw === undefined) continue;
    if (typeof raw !== 'string') {
      errors.push(`${name} must be a valid ISO date or timestamp`);
      continue;
    }
    const dateOnly = /^\d{4}-\d{2}-\d{2}$/.test(raw);
    const timestamp = Date.parse(dateOnly && endOfDate ? `${raw}T23:59:59.999Z` : raw);
    if (!Number.isFinite(timestamp)) {
      errors.push(`${name} must be a valid ISO date or timestamp`);
      continue;
    }
    filters[key] = timestamp;
  }

  if (query.side !== undefined) {
    if (query.side !== 'buy' && query.side !== 'sell') {
      errors.push('side must be "buy" or "sell"');
    } else {
      filters.side = query.side;
    }
  }

  if (
    filters.from !== undefined &&
    filters.to !== undefined &&
    filters.from > filters.to
  ) {
    errors.push('from must be earlier than or equal to to');
  }

  return errors.length ? { ok: false, errors } : { ok: true, filters };
}

function escapeCsvField(value: string | number): string {
  const text = String(value);
  return /[",\r\n]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
}

function authenticate(req: Request): AuthContext {
  return sharedAuthValidator.authenticate(req.headers as Record<string, string | undefined>);
}

function auditActor(auth: AuthContext): string {
  return auth.subjectAddress ?? 'admin';
}

function parseMarketId(raw: string | undefined): { ok: true; id: number } | { ok: false } {
  if (typeof raw !== 'string' || !/^[1-9]\d*$/.test(raw)) {
    return { ok: false };
  }
  const id = Number(raw);
  if (!Number.isSafeInteger(id) || id <= 0) {
    return { ok: false };
  }
  return { ok: true, id };
}

function parsePositiveInteger(value: unknown): number | null {
  if (typeof value === 'number' && Number.isSafeInteger(value) && value > 0) {
    return value;
  }
  if (typeof value === 'string' && /^[1-9]\d*$/.test(value.trim())) {
    const parsed = Number(value.trim());
    return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : null;
  }
  return null;
}

const DEFAULT_ARCHIVE_WINDOW_DAYS = 30;

function loadArchiveWindowDays(env: NodeJS.ProcessEnv = process.env): number {
  const parsed = parsePositiveInteger(env.MARKET_ARCHIVE_WINDOW_DAYS);
  return parsed ?? DEFAULT_ARCHIVE_WINDOW_DAYS;
}

function archiveWindowMs(days: number): number {
  return days * 24 * 60 * 60 * 1000;
}

function parseIfMatchHeader(raw: string | undefined): number | null {
  if (raw === undefined) return null;
  const trimmed = raw.trim();
  const match = /^(?:W\/)?"?([1-9]\d*)"?$/.exec(trimmed);
  if (!match) return null;
  const parsed = Number(match[1]);
  return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : null;
}

function parseExpectedVersion(
  req: Request
): { ok: true; version?: number } | { ok: false; message: string } {
  const ifMatchRaw = req.header('if-match');
  const body = (req.body && typeof req.body === 'object' ? req.body : {}) as Record<
    string,
    unknown
  >;
  const hasHeader = ifMatchRaw !== undefined;
  const hasBody = body.version !== undefined;

  let headerVersion: number | undefined;
  if (hasHeader) {
    const parsed = parseIfMatchHeader(ifMatchRaw);
    if (parsed === null) {
      return { ok: false, message: 'If-Match header must be a positive integer version' };
    }
    headerVersion = parsed;
  }

  let bodyVersion: number | undefined;
  if (hasBody) {
    const parsed =
      typeof body.version === 'number' && Number.isSafeInteger(body.version) && body.version > 0
        ? body.version
        : null;
    if (parsed === null) {
      return { ok: false, message: 'version must be a positive integer' };
    }
    bodyVersion = parsed;
  }

  if (headerVersion !== undefined && bodyVersion !== undefined && headerVersion !== bodyVersion) {
    return { ok: false, message: 'If-Match header and version body field do not match' };
  }

  return { ok: true, version: bodyVersion ?? headerVersion };
}

function validateMarketUpdate(
  rawBody: unknown
): { ok: true; value: MarketUpdateInput } | { ok: false; errors: Array<{ field: string; message: string }> } {
  if (!rawBody || typeof rawBody !== 'object' || Array.isArray(rawBody)) {
    return { ok: false, errors: [{ field: 'body', message: 'Request body must be a JSON object' }] };
  }

  const input = rawBody as Record<string, unknown>;
  const errors: Array<{ field: string; message: string }> = [];
  const patch: MarketUpdateInput = {};

  if (input.title !== undefined) {
    if (typeof input.title !== 'string' || input.title.trim().length === 0) {
      errors.push({ field: 'title', message: 'title must be a non-empty string' });
    } else if (Buffer.byteLength(input.title, 'utf8') > MAX_TITLE_LENGTH) {
      errors.push({ field: 'title', message: `title must be at most ${MAX_TITLE_LENGTH} bytes` });
    } else {
      patch.title = input.title;
    }
  }

  if (input.outcomes !== undefined) {
    if (!Array.isArray(input.outcomes)) {
      errors.push({ field: 'outcomes', message: 'outcomes must be an array of strings' });
    } else {
      if (input.outcomes.length < MIN_OUTCOME_COUNT || input.outcomes.length > MAX_OUTCOME_COUNT) {
        errors.push({
          field: 'outcomes',
          message: `outcomes must contain between ${MIN_OUTCOME_COUNT} and ${MAX_OUTCOME_COUNT} entries`,
        });
      }
      const seen = new Set<string>();
      input.outcomes.forEach((outcome, index) => {
        const field = `outcomes[${index}]`;
        if (typeof outcome !== 'string' || outcome.trim().length === 0) {
          errors.push({ field, message: 'outcome must be a non-empty string' });
        } else if (Buffer.byteLength(outcome, 'utf8') > MAX_OUTCOME_LENGTH) {
          errors.push({ field, message: `outcome must be at most ${MAX_OUTCOME_LENGTH} bytes` });
        } else if (seen.has(outcome)) {
          errors.push({ field, message: 'outcome must be unique' });
        } else {
          seen.add(outcome);
        }
      });
      if (errors.every((e) => !e.field.startsWith('outcomes'))) {
        patch.outcomes = [...(input.outcomes as string[])];
      }
    }
  }

  if (input.expiry !== undefined) {
    if (typeof input.expiry !== 'number' || !Number.isSafeInteger(input.expiry) || input.expiry <= 0) {
      errors.push({ field: 'expiry', message: 'expiry must be a positive integer unix timestamp' });
    } else {
      patch.expiry = input.expiry;
    }
  }

  if (input.status !== undefined) {
    if (typeof input.status !== 'string' || !MARKET_STATUSES.includes(input.status as MarketStatus)) {
      errors.push({ field: 'status', message: `status must be one of: ${MARKET_STATUSES.join(', ')}` });
    } else {
      patch.status = input.status as MarketStatus;
    }
  }

  if (input.totalVolume !== undefined) {
    if (typeof input.totalVolume !== 'string' || !/^\d+$/.test(input.totalVolume)) {
      errors.push({ field: 'totalVolume', message: 'totalVolume must be a non-negative integer string' });
    } else {
      patch.totalVolume = input.totalVolume;
    }
  }

  if (input.settledAt !== undefined) {
    if (typeof input.settledAt !== 'string' || !Number.isFinite(Date.parse(input.settledAt))) {
      errors.push({ field: 'settledAt', message: 'settledAt must be a valid ISO timestamp string' });
    } else {
      patch.settledAt = input.settledAt;
    }
  }

  if (errors.length === 0 && Object.keys(patch).length === 0) {
    errors.push({ field: 'body', message: 'At least one updatable market field must be provided' });
  }

  return errors.length > 0 ? { ok: false, errors } : { ok: true, value: patch };
}

export const marketsRouter = createMarketsRouter();
