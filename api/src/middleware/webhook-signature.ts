/**
 * Webhook signature verification middleware that operates strictly on unparsed
 * raw request bytes BEFORE JSON parsing (#1761).
 */

import { createHmac, timingSafeEqual } from 'crypto';
import type { NextFunction, Request, Response } from 'express';
import { getRequestCorrelationId } from './request-context.js';
import { logger } from '../lib/logger.js';

export const DEFAULT_WEBHOOK_SIGNATURE_HEADER = 'x-predinex-signature';
export const DEFAULT_WEBHOOK_TIMESTAMP_HEADER = 'x-predinex-timestamp';
export const DEFAULT_WEBHOOK_MAX_AGE_SECS = 300;
export const DEFAULT_WEBHOOK_MAX_BODY_BYTES = 256 * 1024;

export type WebhookSignatureRejectionCode =
  | 'WEBHOOK_SECRET_NOT_CONFIGURED'
  | 'WEBHOOK_SIGNATURE_MISSING'
  | 'WEBHOOK_SIGNATURE_INVALID'
  | 'WEBHOOK_TIMESTAMP_INVALID'
  | 'PAYLOAD_TOO_LARGE'
  | 'INVALID_JSON';

export interface WebhookVerifyOptions {
  secret: string | (() => string);
  signatureHeader?: string;
  timestampHeader?: string;
  maxAgeSecs?: number;
  maxBodyBytes?: number;
  nowMs?: () => number;
}

export function verifyWebhookSignatureRaw(
  rawBody: string | Buffer,
  signatureHeader: string | string[] | undefined,
  secret: string,
  timestampHeader?: string | string[] | undefined,
  maxAgeSecs?: number,
  nowMs: number = Date.now()
): { ok: true } | { ok: false; code: WebhookSignatureRejectionCode; message: string } {
  if (!secret || secret.trim().length === 0) {
    return {
      ok: false,
      code: 'WEBHOOK_SECRET_NOT_CONFIGURED',
      message: 'Webhook secret is not configured',
    };
  }

  const signature = Array.isArray(signatureHeader) ? signatureHeader[0] : signatureHeader;
  if (typeof signature !== 'string' || signature.trim().length === 0) {
    return {
      ok: false,
      code: 'WEBHOOK_SIGNATURE_MISSING',
      message: 'Missing webhook signature header',
    };
  }

  const trimmedSig = signature.trim();
  if (!trimmedSig.startsWith('sha256=')) {
    return {
      ok: false,
      code: 'WEBHOOK_SIGNATURE_INVALID',
      message: 'Invalid webhook signature format',
    };
  }

  let signedPayload: string | Buffer = rawBody;
  if (timestampHeader !== undefined) {
    const rawTs = Array.isArray(timestampHeader) ? timestampHeader[0] : timestampHeader;
    if (typeof rawTs !== 'string' || !/^\d+$/.test(rawTs.trim())) {
      return {
        ok: false,
        code: 'WEBHOOK_TIMESTAMP_INVALID',
        message: 'Invalid webhook timestamp header',
      };
    }
    const tsSecs = Number(rawTs.trim());
    const nowSecs = Math.floor(nowMs / 1000);
    const maxSkew = maxAgeSecs ?? DEFAULT_WEBHOOK_MAX_AGE_SECS;
    if (!Number.isSafeInteger(tsSecs) || Math.abs(nowSecs - tsSecs) > maxSkew) {
      return {
        ok: false,
        code: 'WEBHOOK_TIMESTAMP_INVALID',
        message: 'Webhook timestamp outside allowed replay window',
      };
    }
    const bodyText = Buffer.isBuffer(rawBody) ? rawBody.toString('utf8') : rawBody;
    signedPayload = `${tsSecs}:${bodyText}`;
  }

  const expected =
    'sha256=' + createHmac('sha256', secret).update(signedPayload).digest('hex');
  const expectedBuf = Buffer.from(expected, 'utf8');
  const actualBuf = Buffer.from(trimmedSig, 'utf8');

  if (expectedBuf.length !== actualBuf.length || !timingSafeEqual(expectedBuf, actualBuf)) {
    return {
      ok: false,
      code: 'WEBHOOK_SIGNATURE_INVALID',
      message: 'Invalid webhook signature',
    };
  }

  return { ok: true };
}

function readRawRequestBody(req: Request, maxBytes: number): Promise<Buffer> {
  if (Buffer.isBuffer(req.body)) {
    if (req.body.length > maxBytes) {
      return Promise.reject(new Error('PAYLOAD_TOO_LARGE'));
    }
    return Promise.resolve(req.body);
  }
  const existingRaw = (req as unknown as { rawBody?: Buffer | string }).rawBody;
  if (existingRaw !== undefined) {
    const buf = Buffer.isBuffer(existingRaw) ? existingRaw : Buffer.from(existingRaw, 'utf8');
    if (buf.length > maxBytes) {
      return Promise.reject(new Error('PAYLOAD_TOO_LARGE'));
    }
    return Promise.resolve(buf);
  }
  if (typeof req.body === 'string') {
    const buf = Buffer.from(req.body, 'utf8');
    if (buf.length > maxBytes) {
      return Promise.reject(new Error('PAYLOAD_TOO_LARGE'));
    }
    return Promise.resolve(buf);
  }

  return new Promise<Buffer>((resolve, reject) => {
    const chunks: Buffer[] = [];
    let total = 0;
    let settled = false;

    req.on('data', (chunk: Buffer | string) => {
      if (settled) return;
      const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk, 'utf8');
      total += buf.length;
      if (total > maxBytes) {
        settled = true;
        reject(new Error('PAYLOAD_TOO_LARGE'));
        return;
      }
      chunks.push(buf);
    });
    req.on('end', () => {
      if (!settled) {
        settled = true;
        resolve(Buffer.concat(chunks));
      }
    });
    req.on('error', (err) => {
      if (!settled) {
        settled = true;
        reject(err);
      }
    });
  });
}

function rejectWebhook(
  res: Response,
  status: number,
  code: WebhookSignatureRejectionCode,
  message: string
): void {
  const correlationId = getRequestCorrelationId(res);
  logger.warn('webhook_signature_rejected', { code, status });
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
 * Middleware that reads raw unparsed bytes and verifies the HMAC-SHA256
 * signature BEFORE calling `JSON.parse`.
 */
export function createWebhookSignatureMiddleware(options: WebhookVerifyOptions) {
  const signatureHeader = (options.signatureHeader ?? DEFAULT_WEBHOOK_SIGNATURE_HEADER).toLowerCase();
  const timestampHeader = (options.timestampHeader ?? DEFAULT_WEBHOOK_TIMESTAMP_HEADER).toLowerCase();
  const maxBytes = options.maxBodyBytes ?? DEFAULT_WEBHOOK_MAX_BODY_BYTES;
  const maxAgeSecs = options.maxAgeSecs ?? DEFAULT_WEBHOOK_MAX_AGE_SECS;
  const nowMs = options.nowMs ?? Date.now;

  return async (req: Request, res: Response, next: NextFunction): Promise<void> => {
    let rawBuffer: Buffer;
    try {
      rawBuffer = await readRawRequestBody(req, maxBytes);
    } catch (err) {
      if (err instanceof Error && err.message === 'PAYLOAD_TOO_LARGE') {
        rejectWebhook(res, 413, 'PAYLOAD_TOO_LARGE', `Webhook payload exceeds ${maxBytes} bytes`);
        return;
      }
      next(err);
      return;
    }

    const resolvedSecret =
      typeof options.secret === 'function' ? options.secret() : options.secret;
    const rawTimestamp = req.headers[timestampHeader];
    const check = verifyWebhookSignatureRaw(
      rawBuffer,
      req.headers[signatureHeader],
      resolvedSecret,
      rawTimestamp !== undefined ? rawTimestamp : undefined,
      maxAgeSecs,
      nowMs()
    );

    if (!check.ok) {
      const status = check.code === 'WEBHOOK_SECRET_NOT_CONFIGURED' ? 503 : 401;
      rejectWebhook(res, status, check.code, check.message);
      return;
    }

    // Parse JSON only after signature verification passes
    try {
      (req as unknown as { rawBody?: Buffer }).rawBody = rawBuffer;
      req.body = rawBuffer.length === 0 ? {} : JSON.parse(rawBuffer.toString('utf8'));
    } catch {
      rejectWebhook(res, 400, 'INVALID_JSON', 'Invalid JSON webhook payload');
      return;
    }

    next();
  };
}
