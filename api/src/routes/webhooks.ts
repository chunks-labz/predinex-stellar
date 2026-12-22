/**
 * Inbound webhook endpoints (#1761).
 *
 * Raw bytes are authenticated via HMAC-SHA256 before any JSON payload parsing occurs.
 */

import { Router, type Request, type Response } from 'express';
import {
  createWebhookSignatureMiddleware,
  type WebhookVerifyOptions,
} from '../middleware/webhook-signature.js';
import { logger } from '../lib/logger.js';

export function createWebhooksRouter(options?: Partial<WebhookVerifyOptions>): Router {
  const router = Router();
  const resolveSecret =
    options?.secret ??
    (() => process.env.WEBHOOK_INBOUND_SECRET ?? process.env.WEBHOOK_SECRET ?? '');

  const verifyMiddleware = createWebhookSignatureMiddleware({
    secret: resolveSecret,
    signatureHeader: options?.signatureHeader,
    timestampHeader: options?.timestampHeader,
    maxAgeSecs: options?.maxAgeSecs,
    maxBodyBytes: options?.maxBodyBytes,
    nowMs: options?.nowMs,
  });

  router.post('/events', verifyMiddleware, (req: Request, res: Response) => {
    const body = req.body as Record<string, unknown> | undefined;
    const eventType = typeof body?.event === 'string' ? body.event : undefined;
    const eventId = typeof body?.eventId === 'string' ? body.eventId : undefined;

    logger.info('webhook_event_verified', {
      ...(eventType ? { eventType } : {}),
      ...(eventId ? { eventId } : {}),
    });

    res.status(200).json({
      success: true,
      data: {
        verified: true,
        received: true,
        ...(eventType ? { event: eventType } : {}),
        ...(eventId ? { eventId } : {}),
      },
      timestamp: new Date().toISOString(),
    });
  });

  return router;
}

export const webhooksRouter = createWebhooksRouter();
