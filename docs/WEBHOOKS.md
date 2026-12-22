# Webhook Delivery Notes

## Resolution/notification webhook retries

The web notification webhook endpoint (`web/app/api/webhooks/notify/route.ts`) requires a stable client-supplied `eventId` derived from on-chain/event identity.

- Duplicate deliveries with the same `eventId` are treated as idempotent replays and return the original successful result (no duplicate downstream delivery).
- Failed downstream deliveries release the in-flight dedupe claim so a real retry can be attempted.
- Validation happens before delivery/signing; invalid payloads are rejected with `400`.
