/**
 * Tests verifying webhook signatures are validated against unparsed raw bytes
 * BEFORE JSON payload parsing occurs (#1761).
 */
import { createHmac } from 'crypto';
import { afterEach, describe, expect, it, vi } from 'vitest';
import request from 'supertest';
import express from 'express';
import { createApp } from '../src/app.js';
import { createWebhooksRouter } from '../src/routes/webhooks.js';
import { verifyWebhookSignatureRaw } from '../src/middleware/webhook-signature.js';

function sign(rawBody: string, secret: string, timestamp?: number): string {
  const payload = timestamp !== undefined ? `${timestamp}:${rawBody}` : rawBody;
  return 'sha256=' + createHmac('sha256', secret).update(payload).digest('hex');
}

describe('Webhook signature verification before JSON parsing (#1761)', () => {
  const secret = 'test-webhook-secret-1761';

  afterEach(() => {
    delete process.env.WEBHOOK_INBOUND_SECRET;
    vi.restoreAllMocks();
  });

  it('verifies HMAC signatures against exact raw bytes and optional timestamps', () => {
    const raw = '{"event":  "market.settled", "poolId": 1}';
    const sig = sign(raw, secret);
    expect(verifyWebhookSignatureRaw(raw, sig, secret)).toEqual({ ok: true });

    // Whitespace tampering must fail even though parsed JSON would match
    const reserialized = JSON.stringify(JSON.parse(raw));
    expect(verifyWebhookSignatureRaw(reserialized, sig, secret)).toMatchObject({
      ok: false,
      code: 'WEBHOOK_SIGNATURE_INVALID',
    });

    const nowMs = 1_750_000_000_000;
    const nowSecs = Math.floor(nowMs / 1000);
    const tsSig = sign(raw, secret, nowSecs);
    expect(
      verifyWebhookSignatureRaw(raw, tsSig, secret, String(nowSecs), 300, nowMs)
    ).toEqual({ ok: true });

    // Stale timestamp outside replay window fails
    expect(
      verifyWebhookSignatureRaw(raw, tsSig, secret, String(nowSecs - 600), 300, nowMs)
    ).toMatchObject({
      ok: false,
      code: 'WEBHOOK_TIMESTAMP_INVALID',
    });
  });

  it('rejects unauthenticated or badly signed malformed JSON with 401 BEFORE JSON.parse runs', async () => {
    process.env.WEBHOOK_INBOUND_SECRET = secret;
    const app = createApp();
    const parseSpy = vi.spyOn(JSON, 'parse');

    const malformed = '{invalid json payload!!!';
    const missingSigRes = await request(app)
      .post('/api/webhooks/events')
      .set('content-type', 'application/json')
      .send(malformed);

    expect(missingSigRes.status).toBe(401);
    expect(missingSigRes.body.error.code).toBe('WEBHOOK_SIGNATURE_MISSING');
    expect(parseSpy).not.toHaveBeenCalled();

    const wrongSigRes = await request(app)
      .post('/api/webhooks/events')
      .set('content-type', 'application/json')
      .set('x-predinex-signature', 'sha256=' + '0'.repeat(64))
      .send(malformed);

    expect(wrongSigRes.status).toBe(401);
    expect(wrongSigRes.body.error.code).toBe('WEBHOOK_SIGNATURE_INVALID');
    expect(parseSpy).not.toHaveBeenCalled();
  });

  it('returns 400 INVALID_JSON only after valid signature verification passes', async () => {
    process.env.WEBHOOK_INBOUND_SECRET = secret;
    const app = createApp();
    const malformed = '{not-json';
    const res = await request(app)
      .post('/api/webhooks/events')
      .set('content-type', 'application/json')
      .set('x-predinex-signature', sign(malformed, secret))
      .send(malformed);

    expect(res.status).toBe(400);
    expect(res.body.error.code).toBe('INVALID_JSON');
  });

  it('accepts a validly signed raw payload', async () => {
    const router = createWebhooksRouter({ secret });
    const app = express();
    app.use('/api/webhooks', router);

    const rawBody = '{"event":"market.settled","eventId":"evt_42"}';
    const res = await request(app)
      .post('/api/webhooks/events')
      .set('content-type', 'application/json')
      .set('x-predinex-signature', sign(rawBody, secret))
      .send(rawBody);

    expect(res.status).toBe(200);
    expect(res.body.data).toMatchObject({
      verified: true,
      received: true,
      event: 'market.settled',
      eventId: 'evt_42',
    });
  });
});
