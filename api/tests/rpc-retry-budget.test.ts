import { afterEach, describe, expect, it, vi } from 'vitest';
import { runWithCorrelation } from '../src/lib/correlation.js';
import {
  RetryBudget,
  RetryBudgetExhaustedError,
  withRpcRetryBudget,
} from '../src/lib/rpc-retry.js';

afterEach(() => {
  vi.restoreAllMocks();
});

describe('Stellar RPC retry budget (#1763)', () => {
  it('enforces rolling window retry caps across calls and replenishes after expiry', async () => {
    let nowMs = 10_000;
    const budget = new RetryBudget({
      maxRetriesPerWindow: 2,
      windowMs: 1_000,
      now: () => nowMs,
    });

    const stderr: string[] = [];
    vi.spyOn(process.stderr, 'write').mockImplementation((chunk) => {
      stderr.push(String(chunk));
      return true;
    });

    await runWithCorrelation({ correlationId: 'rpc-budget-corr', requestId: 'req-1' }, async () => {
      const fn = vi.fn().mockRejectedValue(new Error('rpc timeout'));
      await expect(
        withRpcRetryBudget({
          operation: 'rpc.simulateTransaction',
          budget,
          maxRetries: 5,
          baseDelayMs: 0,
          fn,
        })
      ).rejects.toThrow(RetryBudgetExhaustedError);
      expect(fn).toHaveBeenCalledTimes(3);
    });

    const parsed = stderr
      .join('')
      .split('\n')
      .filter(Boolean)
      .map((line) => JSON.parse(line) as Record<string, unknown>);
    const exhaustedLog = parsed.find((line) => line.msg === 'stellar_rpc_retry_budget_exhausted');
    expect(exhaustedLog).toMatchObject({
      correlationId: 'rpc-budget-corr',
      operation: 'rpc.simulateTransaction',
    });

    nowMs += 1_001;
    expect(budget.snapshot(nowMs).remaining).toBe(2);
  });
});
