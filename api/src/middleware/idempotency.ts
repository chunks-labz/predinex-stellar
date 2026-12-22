import { createHash } from 'crypto';
import { NextFunction, Request, Response } from 'express';
import { getCorrelationId } from '../lib/correlation.js';
import { logger } from '../lib/logger.js';

/** Request header carrying the caller-supplied idempotency key (#1466). */
export const IDEMPOTENCY_KEY_HEADER = 'idempotency-key';

/** Response header set to `true` when a stored result was replayed. */
export const IDEMPOTENCY_REPLAYED_HEADER = 'Idempotency-Replayed';

const MAX_KEY_LENGTH = 255;
// eslint-disable-next-line no-control-regex
const CONTROL_CHARS_RE = /[\u0000-\u001F\u007F]/;
const DEFAULT_TTL_MS = 60 * 60 * 1000;
const DEFAULT_MAX_ENTRIES = 1000;

interface StoredResult {
  payloadHash: string;
  status: number;
  body: unknown;
  expiresAt: number;
}

/**
 * In-memory store of idempotency keys scoped per caller. Entries expire after
 * a TTL window; the map is bounded and prunes expired entries on access.
 */
export class IdempotencyStore {
  private entries = new Map<string, StoredResult>();
  private inFlight = new Set<string>();

  constructor(
    private readonly ttlMs: number = DEFAULT_TTL_MS,
    private readonly maxEntries: number = DEFAULT_MAX_ENTRIES
  ) {}

  private prune(now: number = Date.now()): void {
    for (const [composite, entry] of this.entries) {
      if (entry.expiresAt <= now) {
        this.entries.delete(composite);
      }
    }
  }

  private composite(caller: string, key: string): string {
    return `${caller}\n${key}`;
  }

  /** Returns the stored result for a key, or `undefined` when unknown/expired. */
  get(caller: string, key: string): StoredResult | undefined {
    this.prune();
    return this.entries.get(this.composite(caller, key));
  }

  /**
   * Claim a key for processing. Returns:
   * - `started` when the key was free (or expired) and is now in flight;
   * - `in-flight` when an identical request is still being processed;
   * - `conflict` when the key was used with a different payload, or a
   *   completed result is already stored (callers should replay instead).
   */
  begin(caller: string, key: string, payloadHash: string): 'started' | 'in-flight' | 'conflict' {
    this.prune();
    const composite = this.composite(caller, key);
    if (this.inFlight.has(composite)) {
      return 'in-flight';
    }
    if (this.entries.has(composite)) {
      // A completed result exists; the middleware replays it via `get`.
      return 'conflict';
    }
    if (this.entries.size >= this.maxEntries) {
      // Bounded store: drop the oldest entry to make room.
      const oldest = this.entries.keys().next();
      if (!oldest.done) {
        this.entries.delete(oldest.value);
      }
    }
    this.inFlight.add(composite);
    return 'started';
  }

  /** Record the completed response for a key and release the in-flight claim. */
  complete(caller: string, key: string, payloadHash: string, status: number, body: unknown): void {
    const composite = this.composite(caller, key);
    this.inFlight.delete(composite);
    this.prune();
    this.entries.set(composite, {
      payloadHash,
      status,
      body,
      expiresAt: Date.now() + this.ttlMs,
    });
  }

  /** Release the in-flight claim without storing a result (failed requests). */
  release(caller: string, key: string): void {
    this.inFlight.delete(this.composite(caller, key));
  }

  /** Drop every stored and in-flight entry (test helper). */
  reset(): void {
    this.entries.clear();
    this.inFlight.clear();
  }
}

/** Default shared store used by routers created without an explicit store. */
export const sharedIdempotencyStore = new IdempotencyStore();

/**
 * Deterministic JSON with recursively sorted object keys, so semantically
 * equal payloads hash identically regardless of key order.
 */
export function canonicalizePayload(value: unknown): string {
  if (value === null || typeof value !== 'object') {
    return JSON.stringify(value) ?? 'undefined';
  }
  if (Array.isArray(value)) {
    return `[${value.map((item) => canonicalizePayload(item)).join(',')}]`;
  }
  const record = value as Record<string, unknown>;
  const keys = Object.keys(record).sort();
  return `{${keys
    .map((key) => `${JSON.stringify(key)}:${canonicalizePayload(record[key])}`)
    .join(',')}}`;
}

export function hashPayload(value: unknown): string {
  return createHash('sha256').update(canonicalizePayload(value)).digest('hex');
}

/** Caller identity for key scoping: hashed `x-api-key` when present, else IP. */
export function idempotencyCallerId(req: Request): string {
  const apiKey = req.headers?.['x-api-key'];
  const key = Array.isArray(apiKey) ? apiKey[0] : apiKey;
  if (key) {
    // Hash so raw keys never sit in memory or in debug dumps (mirrors rate-limit.ts).
    return `token:${createHash('sha256').update(key).digest('hex').slice(0, 32)}`;
  }
  return `ip:${req.ip || req.socket?.remoteAddress || 'unknown'}`;
}

function readKeyHeader(req: Request): string | undefined {
  const raw = req.headers[IDEMPOTENCY_KEY_HEADER];
  const value = Array.isArray(raw) ? raw[0] : raw;
  if (typeof value !== 'string') {
    return undefined;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
}

export interface IdempotencyMiddlewareOptions {
  store?: IdempotencyStore;
  maxKeyLength?: number;
  /** When true, requests without an `Idempotency-Key` header fail with 400. */
  requireKey?: boolean;
}

function sendIdempotencyError(
  res: Response,
  status: number,
  code: string,
  message: string
): void {
  const correlationId = getCorrelationId();
  logger.warn('idempotency_rejected', { code, status });
  res.status(status).json({
    success: false,
    error: {
      code,
      message,
      ...(correlationId ? { correlationId } : {}),
    },
    timestamp: new Date().toISOString(),
  });
}

/**
 * `Idempotency-Key` middleware for state-changing submission endpoints (#1466, #1762).
 *
 * - When `requireKey` is true, requests missing the header fail with 400
 *   `IDEMPOTENCY_KEY_REQUIRED`.
 * - Requests with a key are validated (length <= 255, no control characters),
 *   claimed atomically per `key + caller`, and replayed with
 *   `Idempotency-Replayed: true` for identical retries while conflicting
 *   payloads or concurrent duplicates receive 409.
 * - 5xx responses release the key so the caller may safely retry.
 */
export function createIdempotencyMiddleware(options: IdempotencyMiddlewareOptions = {}) {
  const store = options.store ?? sharedIdempotencyStore;
  const maxKeyLength = options.maxKeyLength ?? MAX_KEY_LENGTH;
  const requireKey = options.requireKey ?? false;

  return (req: Request, res: Response, next: NextFunction): void => {
    const key = readKeyHeader(req);
    if (!key) {
      if (requireKey) {
        sendIdempotencyError(
          res,
          400,
          'IDEMPOTENCY_KEY_REQUIRED',
          'Idempotency-Key header is required'
        );
        return;
      }
      next();
      return;
    }

    if (key.length > maxKeyLength || CONTROL_CHARS_RE.test(key)) {
      sendIdempotencyError(
        res,
        400,
        'IDEMPOTENCY_KEY_INVALID',
        `Idempotency-Key must be at most ${maxKeyLength} printable characters`
      );
      return;
    }

    const caller = idempotencyCallerId(req);
    const payloadHash = hashPayload(req.body);

    const stored = store.get(caller, key);
    if (stored) {
      if (stored.payloadHash !== payloadHash) {
        sendIdempotencyError(
          res,
          409,
          'IDEMPOTENCY_KEY_CONFLICT',
          'This Idempotency-Key was already used with a different payload'
        );
        return;
      }
      res.setHeader(IDEMPOTENCY_REPLAYED_HEADER, 'true');
      res.status(stored.status).json(stored.body);
      return;
    }

    const claim = store.begin(caller, key, payloadHash);
    if (claim === 'in-flight') {
      sendIdempotencyError(
        res,
        409,
        'IDEMPOTENCY_REQUEST_IN_PROGRESS',
        'A request with this Idempotency-Key is still being processed'
      );
      return;
    }
    if (claim === 'conflict') {
      // Stored result with a different payload (raced past `get`).
      sendIdempotencyError(
        res,
        409,
        'IDEMPOTENCY_KEY_CONFLICT',
        'This Idempotency-Key was already used with a different payload'
      );
      return;
    }

    // Capture the handler's response to store it once the handler finishes.
    const originalJson = res.json.bind(res);
    let settled = false;
    res.json = ((body: unknown) => {
      if (settled) {
        return originalJson(body);
      }
      settled = true;
      const status = res.statusCode;
      if (status >= 500) {
        // Transient server failure: do not burn the key.
        store.release(caller, key);
      } else {
        store.complete(caller, key, payloadHash, status, body);
      }
      return originalJson(body);
    }) as Response['json'];

    // If the handler fails without responding, release the claim so the key
    // is not stuck in flight (app-level error handlers respond via res.json,
    // but a hard crash should not poison the key either).
    res.on('close', () => {
      if (!settled) {
        settled = true;
        store.release(caller, key);
      }
    });

    next();
  };
}
