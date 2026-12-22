/**
 * Oracle metadata cache with bounded entries and configurable TTL.
 */

import { normalizeAssetIdentifier, normalizeAssetPair } from '../lib/asset.js';

export interface OracleMetadata {
  feed: string;
  provider: string;
  decimals: number;
  heartbeatSeconds: number;
  description?: string;
  sourceUrl?: string;
  updatedAt?: string;
  extra?: Record<string, unknown>;
}

export type OracleMetadataFetcher = (feed: string) => Promise<OracleMetadata | null>;

export interface OracleMetadataCacheOptions {
  ttlMs?: number;
  maxEntries?: number;
  now?: () => number;
  fetcher?: OracleMetadataFetcher;
}

export interface OracleMetadataCacheStats {
  hits: number;
  misses: number;
  size: number;
  ttlMs: number;
}

interface CacheEntry {
  metadata: OracleMetadata;
  expiresAt: number;
}

export const DEFAULT_ORACLE_METADATA_TTL_MS = 60_000;
const DEFAULT_MAX_ENTRIES = 500;

function positiveInt(value: string | undefined, fallback: number): number {
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : fallback;
}

function normalizeFeedKey(feed: string): string {
  const value = feed.trim();
  if (!value || value.length > 128) {
    throw new TypeError('feed must be a non-empty string of at most 128 characters');
  }
  if (/^\d+$/.test(value)) return `pool:${value}`;
  if (/^pair:/i.test(value)) return `pair:${normalizeAssetPair(value.slice(5))}`;
  if (/^asset:/i.test(value)) return `asset:${normalizeAssetIdentifier(value.slice(6))}`;
  return value;
}

function cloneMetadata(metadata: OracleMetadata): OracleMetadata {
  return {
    ...metadata,
    ...(metadata.extra !== undefined ? { extra: { ...metadata.extra } } : {}),
  };
}

export class OracleMetadataCache {
  private readonly ttlMs: number;
  private readonly maxEntries: number;
  private readonly now: () => number;
  private readonly defaultFetcher?: OracleMetadataFetcher;
  private readonly entries = new Map<string, CacheEntry>();
  private readonly inFlight = new Map<string, Promise<OracleMetadata | null>>();
  private hits = 0;
  private misses = 0;

  constructor(options: OracleMetadataCacheOptions = {}) {
    const ttl =
      options.ttlMs ??
      positiveInt(process.env.ORACLE_METADATA_CACHE_TTL_MS, DEFAULT_ORACLE_METADATA_TTL_MS);
    if (!Number.isFinite(ttl) || ttl <= 0) {
      throw new TypeError('ttlMs must be a positive number');
    }

    const maxEntries = options.maxEntries ?? DEFAULT_MAX_ENTRIES;
    if (!Number.isSafeInteger(maxEntries) || maxEntries <= 0) {
      throw new TypeError('maxEntries must be a positive integer');
    }

    this.ttlMs = ttl;
    this.maxEntries = maxEntries;
    this.now = options.now ?? Date.now;
    this.defaultFetcher = options.fetcher;
  }

  public async get(
    feed: string,
    fetcher: OracleMetadataFetcher | undefined = this.defaultFetcher
  ): Promise<OracleMetadata | null> {
    const key = normalizeFeedKey(feed);
    const currentNow = this.now();
    const cached = this.entries.get(key);

    if (cached && currentNow < cached.expiresAt) {
      this.hits += 1;
      return cloneMetadata(cached.metadata);
    }

    if (cached) {
      this.entries.delete(key);
    }

    this.misses += 1;

    if (!fetcher) {
      return null;
    }

    const existingFlight = this.inFlight.get(key);
    if (existingFlight) {
      const resolved = await existingFlight;
      return resolved ? cloneMetadata(resolved) : null;
    }

    const request = Promise.resolve()
      .then(() => fetcher(key))
      .then((metadata) => {
        if (metadata === null) {
          return null;
        }
        const stored = cloneMetadata({ ...metadata, feed: metadata.feed || key });
        this.writeEntry(key, stored, this.ttlMs);
        return cloneMetadata(stored);
      })
      .finally(() => {
        this.inFlight.delete(key);
      });

    this.inFlight.set(key, request);
    const result = await request;
    return result ? cloneMetadata(result) : null;
  }

  public peek(feed: string): OracleMetadata | null {
    const key = normalizeFeedKey(feed);
    const cached = this.entries.get(key);
    if (!cached) return null;
    if (this.now() >= cached.expiresAt) {
      this.entries.delete(key);
      return null;
    }
    return cloneMetadata(cached.metadata);
  }

  public set(feed: string, metadata: OracleMetadata, ttlMs: number = this.ttlMs): OracleMetadata {
    if (!Number.isFinite(ttlMs) || ttlMs <= 0) {
      throw new TypeError('ttlMs must be a positive number');
    }
    const key = normalizeFeedKey(feed);
    const stored = cloneMetadata({ ...metadata, feed: metadata.feed || key });
    this.writeEntry(key, stored, ttlMs);
    return cloneMetadata(stored);
  }

  public invalidate(feed?: string): void {
    if (feed === undefined) {
      this.entries.clear();
      return;
    }
    this.entries.delete(normalizeFeedKey(feed));
  }

  public size(): number {
    this.pruneExpired(this.now());
    return this.entries.size;
  }

  public stats(): OracleMetadataCacheStats {
    this.pruneExpired(this.now());
    return {
      hits: this.hits,
      misses: this.misses,
      size: this.entries.size,
      ttlMs: this.ttlMs,
    };
  }

  public reset(): void {
    this.entries.clear();
    this.inFlight.clear();
    this.hits = 0;
    this.misses = 0;
  }

  private writeEntry(key: string, metadata: OracleMetadata, ttlMs: number): void {
    const currentNow = this.now();
    this.pruneExpired(currentNow);
    this.entries.delete(key);

    while (this.entries.size >= this.maxEntries) {
      const oldestKey = this.entries.keys().next().value;
      if (oldestKey === undefined) break;
      this.entries.delete(oldestKey);
    }

    this.entries.set(key, {
      metadata,
      expiresAt: currentNow + ttlMs,
    });
  }

  private pruneExpired(currentNow: number): void {
    for (const [key, entry] of this.entries) {
      if (currentNow >= entry.expiresAt) {
        this.entries.delete(key);
      }
    }
  }
}

export const defaultOracleMetadataCache = new OracleMetadataCache();
