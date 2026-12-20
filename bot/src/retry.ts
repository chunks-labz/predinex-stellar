/**
 * Retry utility with exponential back-off and jitter.
 *
 * The delay between attempts follows the formula:
 *   delay = baseDelayMs * 2^(attempt - 1) + jitter
 * where jitter is a random value in [0, baseDelayMs].
 *
 * This avoids thundering-herd problems when multiple bot instances race.
 */

import { logger } from "./logger.js";

export const DEFAULT_RPC_RETRY_BUDGET_MAX = 30;
export const DEFAULT_RPC_RETRY_BUDGET_WINDOW_MS = 60_000;

export class RetryBudgetExhaustedError extends Error {
  readonly code = "RPC_RETRY_BUDGET_EXHAUSTED";

  constructor(
    public readonly label: string,
    public readonly windowMs: number,
    public readonly maxRetriesPerWindow: number,
  ) {
    super(
      `Stellar RPC retry budget exhausted for ${label}: ${maxRetriesPerWindow} retries/${windowMs}ms`,
    );
    this.name = "RetryBudgetExhaustedError";
  }
}

export interface RetryBudgetOptions {
  maxRetriesPerWindow?: number;
  windowMs?: number;
  now?: () => number;
}

export interface RetryBudgetSnapshot {
  used: number;
  remaining: number;
  maxRetriesPerWindow: number;
  windowMs: number;
}

/**
 * Rolling time-window retry budget capping total retries allowed across
 * Stellar RPC calls (#1763). Prevents retry amplification storms during outages.
 */
export class RetryBudget {
  private readonly maxRetriesPerWindow: number;
  private readonly windowMs: number;
  private readonly now: () => number;
  private readonly timestamps: number[] = [];

  constructor(options: RetryBudgetOptions = {}) {
    const max = options.maxRetriesPerWindow ?? DEFAULT_RPC_RETRY_BUDGET_MAX;
    const windowMs = options.windowMs ?? DEFAULT_RPC_RETRY_BUDGET_WINDOW_MS;
    if (!Number.isInteger(max) || max < 0) {
      throw new RangeError("maxRetriesPerWindow must be a non-negative integer");
    }
    if (!Number.isFinite(windowMs) || windowMs <= 0) {
      throw new RangeError("windowMs must be a positive finite number");
    }
    this.maxRetriesPerWindow = max;
    this.windowMs = windowMs;
    this.now = options.now ?? Date.now;
  }

  private prune(currentMs: number): void {
    const cutoff = currentMs - this.windowMs;
    while (this.timestamps.length > 0 && this.timestamps[0]! <= cutoff) {
      this.timestamps.shift();
    }
  }

  tryConsume(currentMs: number = this.now()): boolean {
    this.prune(currentMs);
    if (this.timestamps.length >= this.maxRetriesPerWindow) {
      return false;
    }
    this.timestamps.push(currentMs);
    return true;
  }

  snapshot(currentMs: number = this.now()): RetryBudgetSnapshot {
    this.prune(currentMs);
    const used = this.timestamps.length;
    return {
      used,
      remaining: Math.max(0, this.maxRetriesPerWindow - used),
      maxRetriesPerWindow: this.maxRetriesPerWindow,
      windowMs: this.windowMs,
    };
  }

  reset(): void {
    this.timestamps.length = 0;
  }
}

export interface RetryOptions {
  maxRetries: number;
  baseDelayMs: number;
  /** Human-readable label for log messages */
  label?: string;
  /** Optional predicate — return false to skip retrying a specific error */
  shouldRetry?: (error: unknown, attempt: number) => boolean;
  /** Optional rolling retry budget shared across RPC calls (#1763) */
  retryBudget?: RetryBudget;
  /** Optional hook notified on allowed retries and budget exhaustion */
  onRetryAttempt?: (outcome: "allowed" | "budget_exhausted") => void;
}

function jitteredDelay(baseMs: number, attempt: number): number {
  const exponential = baseMs * Math.pow(2, attempt - 1);
  const jitter = Math.random() * baseMs;
  return Math.min(exponential + jitter, 30_000); // cap at 30 s
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/**
 * Retry `fn` up to `maxRetries` additional times on failure.
 * Returns the result of the first successful attempt.
 * Throws `RetryBudgetExhaustedError` immediately if `retryBudget` is exhausted,
 * or the last error if all attempts fail.
 */
export async function withRetry<T>(
  fn: () => Promise<T>,
  options: RetryOptions,
): Promise<T> {
  const { maxRetries, baseDelayMs, label = "operation", retryBudget, onRetryAttempt } = options;
  let lastError: unknown;

  for (let attempt = 1; attempt <= maxRetries + 1; attempt++) {
    try {
      return await fn();
    } catch (err) {
      lastError = err;

      if (err instanceof RetryBudgetExhaustedError) {
        throw err;
      }

      const shouldRetry = options.shouldRetry
        ? options.shouldRetry(err, attempt)
        : true;

      if (!shouldRetry || attempt > maxRetries) {
        logger.error(`${label} failed permanently`, {
          attempt,
          maxRetries,
          error: String(err),
        });
        throw err;
      }

      if (retryBudget && !retryBudget.tryConsume()) {
        onRetryAttempt?.("budget_exhausted");
        const snap = retryBudget.snapshot();
        logger.warn(`${label} retry budget exhausted`, {
          attempt,
          maxRetries,
          budgetWindowMs: snap.windowMs,
          maxRetriesPerWindow: snap.maxRetriesPerWindow,
        });
        throw new RetryBudgetExhaustedError(label, snap.windowMs, snap.maxRetriesPerWindow);
      }

      onRetryAttempt?.("allowed");
      const delay = jitteredDelay(baseDelayMs, attempt);
      logger.warn(`${label} failed, retrying`, {
        attempt,
        maxRetries,
        retryAfterMs: Math.round(delay),
        error: String(err),
      });

      await sleep(delay);
    }
  }

  throw lastError;
}
