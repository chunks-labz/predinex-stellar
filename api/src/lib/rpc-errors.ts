/**
 * Stable error classification and timeout wrappers for Stellar / Soroban RPC calls (#1765).
 */

import type { Response } from 'express';
import { getRequestCorrelationId } from '../middleware/request-context.js';
import { logger } from './logger.js';

export const RPC_TIMEOUT_ERROR_CODE = 'RPC_TIMEOUT' as const;
export const DEFAULT_RPC_TIMEOUT_MS = 10_000;

export class RpcTimeoutError extends Error {
  readonly code = RPC_TIMEOUT_ERROR_CODE;
  readonly statusCode = 504;

  constructor(
    public readonly operation: string,
    public readonly timeoutMs: number,
    message = `Stellar RPC call "${operation}" timed out after ${timeoutMs}ms`
  ) {
    super(message);
    this.name = 'RpcTimeoutError';
  }
}

export function isRpcTimeoutError(error: unknown): boolean {
  if (error instanceof RpcTimeoutError) return true;
  if (!error || typeof error !== 'object') {
    return typeof error === 'string' && /timed?\s*out/i.test(error);
  }
  const err = error as { name?: unknown; code?: unknown; message?: unknown; cause?: unknown };
  if (
    err.code === RPC_TIMEOUT_ERROR_CODE ||
    err.code === 'UPSTREAM_TIMEOUT' ||
    err.code === 'ETIMEDOUT' ||
    err.code === 'UND_ERR_CONNECT_TIMEOUT' ||
    err.code === 'UND_ERR_HEADERS_TIMEOUT'
  ) {
    return true;
  }
  if (err.name === 'TimeoutError' || err.name === 'AbortError' || err.name === 'UpstreamTimeoutError') {
    return true;
  }
  if (typeof err.message === 'string' && /timed?\s*out|aborted due to timeout/i.test(err.message)) {
    return true;
  }
  if (err.cause !== undefined && err.cause !== error) {
    return isRpcTimeoutError(err.cause);
  }
  return false;
}

export async function withRpcTimeout<T>(
  operation: string,
  fn: () => Promise<T>,
  timeoutMs: number = DEFAULT_RPC_TIMEOUT_MS
): Promise<T> {
  if (!Number.isFinite(timeoutMs) || timeoutMs <= 0) {
    return fn();
  }

  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      fn(),
      new Promise<never>((_resolve, reject) => {
        timer = setTimeout(() => {
          reject(new RpcTimeoutError(operation, timeoutMs));
        }, timeoutMs);
      }),
    ]);
  } catch (error) {
    if (isRpcTimeoutError(error) && !(error instanceof RpcTimeoutError)) {
      throw new RpcTimeoutError(operation, timeoutMs);
    }
    throw error;
  } finally {
    if (timer) clearTimeout(timer);
  }
}

export function sendRpcTimeoutResponse(res: Response, error: unknown): boolean {
  if (!isRpcTimeoutError(error)) return false;
  const correlationId = getRequestCorrelationId(res);
  const message =
    error instanceof Error && error.message ? error.message : 'Stellar RPC request timed out';
  logger.warn('rpc_request_timeout', {
    code: RPC_TIMEOUT_ERROR_CODE,
    message,
  });
  res.status(504).json({
    success: false,
    error: {
      code: RPC_TIMEOUT_ERROR_CODE,
      message,
      ...(correlationId ? { correlationId } : {}),
    },
    timestamp: new Date().toISOString(),
  });
  return true;
}
