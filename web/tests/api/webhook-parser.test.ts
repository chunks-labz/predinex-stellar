import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';

vi.mock('../../app/lib/runtime-config', () => ({
  getRuntimeConfig: vi.fn(),
  __resetRuntimeConfigForTests: vi.fn(),
}));

import { getRuntimeConfig } from '../../app/lib/runtime-config';
import { POST, __resetWebhookDedupeForTests } from '../../app/api/webhooks/notify/route';

const DESTINATION = 'https://receiver.example/hooks/predinex';

function enableWebhooks() {
  vi.mocked(getRuntimeConfig).mockReturnValue({
    webhook: { url: DESTINATION, enabled: true },
  } as unknown as ReturnType<typeof getRuntimeConfig>);
}

function postRequest(body: unknown): Request {
  return new Request('http://localhost/api/webhooks/notify', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
}

function validEvent(overrides: Record<string, unknown> = {}) {
  return {
    event: 'bet_placed',
    eventId: 'evt_contract_1',
    timestamp: '2026-05-29T21:33:20.000Z',
    poolId: 7,
    user: 'GUSER',
    data: { outcome: 'A', amount: 25 },
    ...overrides,
  };
}

describe('webhook event parser contract', () => {
  let fetchSpy: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    __resetWebhookDedupeForTests();
    process.env.WEBHOOK_SECRET = 'super-secret-signing-key';
    enableWebhooks();
    fetchSpy = vi.fn().mockResolvedValue(new Response('', { status: 200 }));
    vi.stubGlobal('fetch', fetchSpy);
  });

  afterEach(() => {
    delete process.env.WEBHOOK_SECRET;
    vi.unstubAllGlobals();
    vi.resetAllMocks();
  });

  it.each([
    ['null body', null],
    ['array body', []],
    ['primitive body', 'not-an-object'],
  ])('rejects a %s', async (_label, body) => {
    const response = await POST(postRequest(body));

    expect(response.status).toBe(400);
    expect(await response.json()).toEqual({ error: 'invalid_event' });
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it.each([
    ['missing', undefined],
    ['empty', ''],
    ['too long', 'e'.repeat(201)],
    ['non-string', 42],
  ])('rejects an event ID that is %s', async (_label, eventId) => {
    const body = validEvent();
    if (eventId === undefined) delete (body as Record<string, unknown>).eventId;
    else body.eventId = eventId as string;

    const response = await POST(postRequest(body));

    expect(response.status).toBe(400);
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it('accepts an event ID at the 200 character boundary', async () => {
    const response = await POST(postRequest(validEvent({ eventId: 'e'.repeat(200) })));

    expect(response.status).toBe(200);
    expect(fetchSpy).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['missing', undefined],
    ['empty', ''],
    ['not a date', 'not-a-timestamp'],
    ['non-string', 1_700_000_000],
  ])('rejects a timestamp that is %s', async (_label, timestamp) => {
    const body = validEvent();
    if (timestamp === undefined) delete (body as Record<string, unknown>).timestamp;
    else body.timestamp = timestamp as string;

    const response = await POST(postRequest(body));

    expect(response.status).toBe(400);
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it.each([
    ['event type', { event: 'unknown_event' }],
    ['event type casing', { event: 'BET_PLACED' }],
    ['fractional poolId', { poolId: 1.5 }],
    ['string poolId', { poolId: '7' }],
    ['non-string user', { user: 123 }],
    ['null data', { data: null }],
    ['array data', { data: [1, 2] }],
    ['string data', { data: 'raw' }],
  ])('rejects an invalid %s', async (_label, overrides) => {
    const response = await POST(postRequest(validEvent(overrides)));

    expect(response.status).toBe(400);
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it.each(['pool_created', 'bet_placed', 'pool_settled', 'payout_claimed'])(
    'accepts the supported event type %s',
    async (event) => {
      const response = await POST(postRequest(validEvent({ event, eventId: `evt_${event}` })));

      expect(response.status).toBe(200);
      expect(fetchSpy).toHaveBeenCalledTimes(1);
      const [, init] = fetchSpy.mock.calls[0] as [string, RequestInit];
      const headers = init.headers as Record<string, string>;
      expect(headers['X-Predinex-Event']).toBe(event);
      expect(JSON.parse(init.body as string).event).toBe(event);
    },
  );

  it('rebuilds the forwarded payload from known fields and strips unknown keys', async () => {
    const response = await POST(
      postRequest(
        validEvent({
          event: 'payout_claimed',
          eventId: 'evt_rebuild',
          admin: true,
          __proto__: { polluted: true },
        }),
      ),
    );

    expect(response.status).toBe(200);
    const [, init] = fetchSpy.mock.calls[0] as [string, RequestInit];
    const forwarded = JSON.parse(init.body as string);

    expect(Object.keys(forwarded).sort()).toEqual(
      ['data', 'event', 'eventId', 'poolId', 'timestamp', 'user'].sort(),
    );
    expect(forwarded).toEqual({
      event: 'payout_claimed',
      eventId: 'evt_rebuild',
      timestamp: '2026-05-29T21:33:20.000Z',
      poolId: 7,
      user: 'GUSER',
      data: { outcome: 'A', amount: 25 },
    });
  });

  it('omits optional poolId/user fields that are absent and defaults data to an object', async () => {
    const response = await POST(
      postRequest({
        event: 'pool_settled',
        eventId: 'evt_minimal',
        timestamp: '2026-05-29T21:33:20.000Z',
      }),
    );

    expect(response.status).toBe(200);
    const [, init] = fetchSpy.mock.calls[0] as [string, RequestInit];
    const forwarded = JSON.parse(init.body as string);

    expect(forwarded).toEqual({
      event: 'pool_settled',
      eventId: 'evt_minimal',
      timestamp: '2026-05-29T21:33:20.000Z',
      data: {},
    });
    expect(forwarded).not.toHaveProperty('poolId');
    expect(forwarded).not.toHaveProperty('user');
  });
});
