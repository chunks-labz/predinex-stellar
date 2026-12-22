/**
 * Bounded sliding-window retry budget for Stellar / Soroban RPC calls (#1763).
 *
 * Prevents retry amplification storms during RPC degradation by capping total
 * retries allowed across calls within a rolling time window. Warning logs on
 * exhaustion automatically attach the active correlationId via `logger`.
 */

import { logger } from './logger.js';

export const DEFAULT_RPC_RETRY_BUDGET_MAX = 30;
export const DEFAULT_RPC_RETRY_BUDGET_WINDOW_MS = 60_000;

export class RetryBudgetExhaustedError extends Error {
  readonly code = 'RPC_RETRY_BUDGET_EXHAUSTED';

  constructor(
    public readonly operation: string,
    public readonly windowMs: number,
    public readonly maxRetriesPerWindow: number
  ) {
    super(
      `Stellar RPC retry budget exhausted for ${operation}: ${maxRetriesPerWindow} retries/${windowMs}ms`
    );
    this.name = 'RetryBudgetExhaustedError';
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

export class RetryBudget {
  private readonly maxRetriesPerWindow: number;
  private readonly windowMs: number;
  private readonly now: () => number;
  private readonly retryTimestamps: number[] = [];

  constructor(options: RetryBudgetOptions = {}) {
    const max = options.maxRetriesPerWindow ?? DEFAULT_RPC_RETRY_BUDGET_MAX;
    const windowMs = options.windowMs ?? DEFAULT_RPC_RETRY_BUDGET_WINDOW_MS;
    if (!Number.isInteger(max) || max < 0) {
      throw new RangeError('maxRetriesPerWindow must be a non-negative integer');
    }
    if (!Number.isFinite(windowMs) || windowMs <= 0) {
      throw new RangeError('windowMs must be a positive finite number');
    }
    this.maxRetriesPerWindow = max;
    this.windowMs = windowMs;
    this.now = options.now ?? Date.now;
  }

  private prune(currentMs: number): void {
    const cutoff = currentMs - this.windowMs;
    while (this.retryTimestamps.length > 0 && this.retryTimestamps[0] <= cutoff) {
      this.retryTimestamps.shift();
    }
  }

  tryConsume(currentMs: number = this.now()): boolean {
    this.prune(currentMs);
    if (this.retryTimestamps.length >= this.maxRetriesPerWindow) {
      return false;
    }
    this.retryTimestamps.push(currentMs);
    return true;
  }

  consumeOrThrow(operation: string, currentMs: number = this.now()): void {
    if (!this.tryConsume(currentMs)) {
      logger.warn('stellar_rpc_retry_budget_exhausted', {
        operation,
        windowMs: this.windowMs,
        maxRetriesPerWindow: this.maxRetriesPerWindow,
      });
      throw new RetryBudgetExhaustedError(operation, this.windowMs, this.maxRetriesPerWindow);
    }
  }

  snapshot(currentMs: number = this.now()): RetryBudgetSnapshot {
    this.prune(currentMs);
    const used = this.retryTimestamps.length;
    return {
      used,
      remaining: Math.max(0, this.maxRetriesPerWindow - used),
      maxRetriesPerWindow: this.maxRetriesPerWindow,
      windowMs: this.windowMs,
    };
  }

  reset(): void {
    this.retryTimestamps.length = 0;
  }
}

export const sharedStellarRpcRetryBudget = new RetryBudget();

export interface RpcRetryPolicy<T> {
  operation: string;
  fn: () => Promise<T>;
  maxRetries?: number;
  baseDelayMs?: number;
  budget?: RetryBudget;
  shouldRetry?: (error: unknown) => boolean;
}

export async function withRpcRetryBudget<T>(policy: RpcRetryPolicy<T>): Promise<T> {
  const maxRetries = policy.maxRetries ?? 2;
  const baseDelayMs = policy.baseDelayMs ?? 150;
  const budget = policy.budget ?? sharedStellarRpcRetryBudget;
  const shouldRetry = policy.shouldRetry ?? (() => true);

  let lastError: unknown;
  for (let attempt = 0; attempt <= maxRetries; attempt += 1) {
    try {
      return await policy.fn();
    } catch (error) {
      lastError = error;
      if (error instanceof RetryBudgetExhaustedError || !shouldRetry(error) || attempt === maxRetries) {
        throw error;
      }
      budget.consumeOrThrow(policy.operation);
      const delayMs = baseDelayMs * 2 ** attempt;
      logger.warn('stellar_rpc_retrying', {
        operation: policy.operation,
        attempt: attempt + 1,
        maxRetries,
        delayMs,
      });
      if (delayMs > 0) {
        await new Promise<void>((resolve) => setTimeout(resolve, delayMs));
      }
    }
  }
  throw lastError;
}
