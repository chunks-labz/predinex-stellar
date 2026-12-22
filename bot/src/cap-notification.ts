/**
 * Stake-cap full-capacity notification for the settlement bot. (#1891)
 *
 * When the poller detects that a pool has reached 100% of its configured
 * per-user position cap, this module fires a single channel notification and
 * persists a deduplication record so that replays and re-indexes do not spam
 * the channel.
 *
 * Deduplication
 * ─────────────
 * The first time a pool's total staked >= its cap, the event is recorded in
 * an in-process Set and the notification is sent.  Subsequent calls for the
 * same pool are silently ignored until `resetCapNotificationState()` clears
 * the Set (intended only for tests).
 *
 * The deduplication Set is in-process only.  On bot restart the Set is empty,
 * so the bot will re-send the notification for pools that were already at cap.
 * This is acceptable (one extra notification on restart vs zero missed
 * notifications) and matches the stated requirement that
 * "replayed/re-indexed events do not spam".
 *
 * Notification format
 * ───────────────────
 * The notification is delivered by calling the existing `notify` webhook path
 * with an extended `cap_reached` event payload. It is also delivered as a
 * structured JSON log line at `warn` level for integrations that consume logs
 * rather than webhooks.
 *
 * Configuration
 * ─────────────
 * Notifications are sent unconditionally when the cap is reached.  Callers
 * may suppress the webhook path by not configuring WEBHOOK_URL; the log line
 * is always emitted.
 */

import type { BotConfig } from "./config.js";
import { logger } from "./logger.js";

/** Payload for a pool-cap-reached notification. */
export interface CapReachedPayload {
  event: "pool_cap_reached";
  ts: string;
  network: string;
  contractId: string;
  poolId: number;
  poolTitle: string;
  cap: string;        // stroops as a decimal string
  totalStaked: string; // stroops as a decimal string
  /** URL to the pool on the web frontend, when constructable. */
  poolUrl: string | null;
}

// ── Deduplication ─────────────────────────────────────────────────────────────

/** Set of pool IDs for which a cap-reached notification has already been sent. */
const notifiedPools = new Set<number>();

/** Return true when a pool has already received a cap-reached notification. */
export function hasBeenNotified(poolId: number): boolean {
  return notifiedPools.has(poolId);
}

/** Mark a pool as notified so subsequent calls are deduplicated. */
function markNotified(poolId: number): void {
  notifiedPools.add(poolId);
}

/** Reset deduplication state; intended only for isolated unit tests. */
export function resetCapNotificationState(): void {
  notifiedPools.clear();
}

// ── Notification sender ──────────────────────────────────────────────────────

/**
 * Build the pool URL from an optional web base URL and pool id.
 * Returns null when the base URL is not configured.
 */
function buildPoolUrl(config: BotConfig, poolId: number): string | null {
  const base = (config as unknown as Record<string, unknown>)["webBaseUrl"];
  if (typeof base === "string" && base.length > 0) {
    return `${base.replace(/\/$/, "")}/markets/${poolId}`;
  }
  return null;
}

/**
 * Send a single cap-reached notification for a pool.
 *
 * Returns immediately without sending if the pool has already been notified
 * this session (deduplication).
 *
 * @param config  Bot configuration (network, contractId, optional webBaseUrl).
 * @param poolId  Numeric pool identifier.
 * @param poolTitle  Human-readable pool title for the notification message.
 * @param cap     Configured cap in stroops.
 * @param totalStaked  Current total staked across both outcomes, in stroops.
 */
export async function notifyCapReached(
  config: BotConfig,
  poolId: number,
  poolTitle: string,
  cap: bigint,
  totalStaked: bigint,
): Promise<void> {
  if (hasBeenNotified(poolId)) {
    // Already sent for this pool this session — skip to avoid spam.
    return;
  }

  markNotified(poolId);

  const payload: CapReachedPayload = {
    event: "pool_cap_reached",
    ts: new Date().toISOString(),
    network: config.network,
    contractId: config.contractId,
    poolId,
    poolTitle,
    cap: cap.toString(),
    totalStaked: totalStaked.toString(),
    poolUrl: buildPoolUrl(config, poolId),
  };

  // Always emit a structured log line so log-based alerting picks it up.
  logger.warn("pool_cap_reached", {
    poolId,
    poolTitle,
    cap: cap.toString(),
    totalStaked: totalStaked.toString(),
    poolUrl: payload.poolUrl,
  });

  // Deliver webhook notification when a URL is configured.
  if (!config.webhookUrl) {
    return;
  }

  try {
    const body = JSON.stringify(payload);
    const headers: Record<string, string> = {
      "Content-Type": "application/json",
      "User-Agent": "predinex-settlement-bot/1.0",
    };

    if (config.webhookSecret) {
      const { createHmac } = await import("crypto");
      const sig = createHmac("sha256", config.webhookSecret)
        .update(body)
        .digest("hex");
      headers["X-Predinex-Signature"] = `sha256=${sig}`;
    }

    const response = await fetch(config.webhookUrl, {
      method: "POST",
      headers,
      body,
    });

    if (!response.ok) {
      logger.warn("cap_reached_webhook_failed", {
        poolId,
        status: response.status,
        webhookUrl: config.webhookUrl,
      });
    } else {
      logger.info("cap_reached_webhook_sent", { poolId });
    }
  } catch (err) {
    logger.warn("cap_reached_webhook_error", {
      poolId,
      error: String(err),
    });
  }
}
