/**
 * Server-side request correlation helper for Next.js App Router API routes (#1767).
 * Separated from `logger.ts` so browser bundles do not pull `node:async_hooks`.
 */

import { AsyncLocalStorage } from 'node:async_hooks';
import { randomUUID } from 'node:crypto';
import {
  registerCorrelationProvider,
  type RequestCorrelationMetadata,
} from './logger';

const CORRELATION_ID_RE = /^[A-Za-z0-9._:-]{1,128}$/;

const storage = new AsyncLocalStorage<RequestCorrelationMetadata>();
registerCorrelationProvider(() => storage.getStore());

function validId(raw: string | null): string | undefined {
  if (!raw) return undefined;
  const trimmed = raw.trim();
  return CORRELATION_ID_RE.test(trimmed) ? trimmed : undefined;
}

export function resolveRequestCorrelation(headers: Headers): RequestCorrelationMetadata {
  const corr = validId(headers.get('x-correlation-id'));
  const reqId = validId(headers.get('x-request-id'));
  const correlationId = corr ?? reqId ?? randomUUID();
  return {
    correlationId,
    requestId: reqId ?? corr ?? correlationId,
  };
}

export function getActiveRequestCorrelation(): RequestCorrelationMetadata | undefined {
  return storage.getStore();
}

export async function withRequestCorrelation<T extends Response>(
  request: Request,
  handler: (correlation: RequestCorrelationMetadata) => Promise<T> | T
): Promise<T> {
  const correlation = resolveRequestCorrelation(request.headers);
  const response = await storage.run(correlation, () => handler(correlation));
  response.headers.set('X-Correlation-ID', correlation.correlationId);
  response.headers.set('X-Request-ID', correlation.requestId ?? correlation.correlationId);
  return response;
}
