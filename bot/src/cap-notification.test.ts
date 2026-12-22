/**
 * Unit tests for bot/src/cap-notification.ts (#1891)
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import {
  notifyCapReached,
  hasBeenNotified,
  resetCapNotificationState,
  type CapReachedPayload,
} from "./cap-notification.js";
import type { BotConfig } from "./config.js";

// Minimal BotConfig stub
function makeConfig(overrides: Partial<BotConfig> = {}): BotConfig {
  return {
    network: "testnet",
    contractId: "CTEST1234",
    webhookUrl: null,
    webhookSecret: null,
    // All other required fields can be defaulted; we only use the above in notification
    ...overrides,
  } as unknown as BotConfig;
}

beforeEach(() => {
  resetCapNotificationState();
});

describe("deduplication", () => {
  it("hasBeenNotified returns false before first notification", () => {
    expect(hasBeenNotified(1)).toBe(false);
  });

  it("hasBeenNotified returns true after notification is sent", async () => {
    await notifyCapReached(makeConfig(), 1, "Test Pool", 1_000_000n, 1_000_000n);
    expect(hasBeenNotified(1)).toBe(true);
  });

  it("does not send a second notification for the same pool", async () => {
    let callCount = 0;
    // Patch global fetch to count calls
    const origFetch = globalThis.fetch;
    globalThis.fetch = vi.fn(async () => {
      callCount++;
      return new Response(null, { status: 200 });
    }) as typeof fetch;

    const config = makeConfig({ webhookUrl: "https://example.com/hook" } as Partial<BotConfig>);
    await notifyCapReached(config, 2, "Pool A", 500n, 500n);
    await notifyCapReached(config, 2, "Pool A", 500n, 500n); // duplicate
    expect(callCount).toBe(1);

    globalThis.fetch = origFetch;
  });

  it("sends notifications for distinct pools independently", async () => {
    let callCount = 0;
    const origFetch = globalThis.fetch;
    globalThis.fetch = vi.fn(async () => {
      callCount++;
      return new Response(null, { status: 200 });
    }) as typeof fetch;

    const config = makeConfig({ webhookUrl: "https://example.com/hook" } as Partial<BotConfig>);
    await notifyCapReached(config, 10, "Pool 10", 1000n, 1000n);
    await notifyCapReached(config, 11, "Pool 11", 2000n, 2000n);
    expect(callCount).toBe(2);

    globalThis.fetch = origFetch;
  });
});

describe("webhook payload", () => {
  it("sends a valid cap_reached payload", async () => {
    let sentPayload: CapReachedPayload | null = null;
    const origFetch = globalThis.fetch;
    globalThis.fetch = vi.fn(async (_url: RequestInfo | URL, init?: RequestInit) => {
      sentPayload = JSON.parse(init?.body as string) as CapReachedPayload;
      return new Response(null, { status: 200 });
    }) as typeof fetch;

    const config = makeConfig({ webhookUrl: "https://example.com/hook" } as Partial<BotConfig>);
    await notifyCapReached(config, 42, "Will Team Win?", 5_000_000n, 5_000_000n);

    expect(sentPayload).not.toBeNull();
    expect(sentPayload!.event).toBe("pool_cap_reached");
    expect(sentPayload!.poolId).toBe(42);
    expect(sentPayload!.poolTitle).toBe("Will Team Win?");
    expect(sentPayload!.cap).toBe("5000000");
    expect(sentPayload!.totalStaked).toBe("5000000");
    expect(sentPayload!.network).toBe("testnet");
    expect(sentPayload!.contractId).toBe("CTEST1234");

    globalThis.fetch = origFetch;
  });

  it("does not call fetch when webhookUrl is not configured", async () => {
    let fetched = false;
    const origFetch = globalThis.fetch;
    globalThis.fetch = vi.fn(async () => {
      fetched = true;
      return new Response(null, { status: 200 });
    }) as typeof fetch;

    await notifyCapReached(makeConfig(), 99, "No Webhook", 100n, 100n);
    expect(fetched).toBe(false);

    globalThis.fetch = origFetch;
  });
});

describe("resetCapNotificationState", () => {
  it("clears the notified set", async () => {
    await notifyCapReached(makeConfig(), 1, "P", 1n, 1n);
    expect(hasBeenNotified(1)).toBe(true);
    resetCapNotificationState();
    expect(hasBeenNotified(1)).toBe(false);
  });
});
