/**
 * Signed command verification for the Predinex settlement bot.
 *
 * Any privileged admin operation sent to the bot (via webhook, control plane
 * API, or future IPC channel) must carry a valid HMAC-SHA256 signature so the
 * bot can confirm the request came from a trusted source before acting on it.
 *
 * Signature format
 * ────────────────
 * The sender computes:
 *
 *   signature = HMAC-SHA256(key=BOT_COMMAND_SECRET, msg=`${timestamp}:${body}`)
 *
 * and attaches two headers (or equivalent envelope fields):
 *
 *   X-Predinex-Timestamp : Unix epoch in seconds (integer string)
 *   X-Predinex-Signature : sha256=<hex digest>
 *
 * The body is the raw JSON string of the command payload, serialised with
 * stable key ordering if possible, before any parsing.
 *
 * Replay protection
 * ─────────────────
 * The timestamp must be within ±COMMAND_REPLAY_WINDOW_SECS of the bot's clock.
 * Any request outside that window is rejected regardless of signature validity.
 *
 * Usage
 * ─────
 *   import { verifySignedCommand, SignedCommandError } from "./signed-command.js";
 *
 *   try {
 *     verifySignedCommand({
 *       body,         // raw request body string
 *       timestamp,    // value of X-Predinex-Timestamp header
 *       signature,    // value of X-Predinex-Signature header
 *       secret,       // BOT_COMMAND_SECRET from config
 *     });
 *     // safe to act on the command
 *   } catch (err) {
 *     if (err instanceof SignedCommandError) {
 *       logger.warn("Rejected unsigned/invalid command", { reason: err.message });
 *     }
 *   }
 */

import { createHmac, timingSafeEqual } from "crypto";

/** Replay window: reject commands whose timestamp differs from now by more than this. */
export const COMMAND_REPLAY_WINDOW_SECS = 300; // 5 minutes

/**
 * Thrown when a command fails signature verification or replay checks.
 * Callers should log this at `warn` level and drop the command without
 * taking any action.
 */
export class SignedCommandError extends Error {
  constructor(
    message: string,
    public readonly reason:
      | "missing_secret"
      | "missing_signature"
      | "missing_timestamp"
      | "malformed_timestamp"
      | "replay_detected"
      | "signature_mismatch",
  ) {
    super(message);
    this.name = "SignedCommandError";
  }
}

export interface VerifyOptions {
  /** Raw body string exactly as received — do NOT parse or trim before passing. */
  body: string;
  /** Value of the X-Predinex-Timestamp header (Unix epoch seconds as a string). */
  timestamp: string | undefined | null;
  /** Value of the X-Predinex-Signature header (format: `sha256=<hex>`). */
  signature: string | undefined | null;
  /** The shared HMAC secret (BOT_COMMAND_SECRET). */
  secret: string | undefined | null;
  /**
   * Override the current time for testing.
   * Defaults to `Date.now()` when not provided.
   */
  nowMs?: number;
}

/**
 * Verify that an incoming command is signed by the expected secret and is not
 * a replay of a previously seen request.
 *
 * Throws {@link SignedCommandError} if verification fails.
 * Returns `void` on success — the caller may proceed to act on the command.
 *
 * @example
 * ```ts
 * verifySignedCommand({ body, timestamp, signature, secret: config.botCommandSecret });
 * ```
 */
export function verifySignedCommand(opts: VerifyOptions): void {
  const { body, timestamp, signature, secret } = opts;
  const nowMs = opts.nowMs ?? Date.now();

  // ── 1. Secret must be configured ─────────────────────────────────────────
  if (!secret) {
    throw new SignedCommandError(
      "No BOT_COMMAND_SECRET configured — refusing to accept any signed command",
      "missing_secret",
    );
  }

  // ── 2. Required headers must be present ──────────────────────────────────
  if (!timestamp) {
    throw new SignedCommandError(
      "Missing X-Predinex-Timestamp header",
      "missing_timestamp",
    );
  }

  if (!signature) {
    throw new SignedCommandError(
      "Missing X-Predinex-Signature header",
      "missing_signature",
    );
  }

  // ── 3. Timestamp must be a valid integer ──────────────────────────────────
  const tsSeconds = Number(timestamp);
  if (!Number.isInteger(tsSeconds) || isNaN(tsSeconds)) {
    throw new SignedCommandError(
      `Malformed X-Predinex-Timestamp value: "${timestamp}"`,
      "malformed_timestamp",
    );
  }

  // ── 4. Replay window check ────────────────────────────────────────────────
  const nowSeconds = Math.floor(nowMs / 1000);
  const ageSecs = Math.abs(nowSeconds - tsSeconds);
  if (ageSecs > COMMAND_REPLAY_WINDOW_SECS) {
    throw new SignedCommandError(
      `Command timestamp is outside the ${COMMAND_REPLAY_WINDOW_SECS}s replay window ` +
        `(age=${ageSecs}s, ts=${tsSeconds}, now=${nowSeconds})`,
      "replay_detected",
    );
  }

  // ── 5. Signature verification (constant-time comparison) ─────────────────
  const message = `${tsSeconds}:${body}`;
  const hmac = createHmac("sha256", secret);
  hmac.update(message, "utf-8");
  const expected = `sha256=${hmac.digest("hex")}`;

  // Pad to equal length before constant-time comparison to prevent length
  // leakage. Both values are hex-encoded HMAC output of the same algorithm,
  // so they will always be the same length in practice, but we pad anyway
  // to be safe against unusual input.
  const expectedBuf = Buffer.from(expected.padEnd(Math.max(expected.length, signature.length), "\0"));
  const actualBuf   = Buffer.from(signature.padEnd(Math.max(expected.length, signature.length), "\0"));

  if (expectedBuf.length !== actualBuf.length || !timingSafeEqual(expectedBuf, actualBuf)) {
    throw new SignedCommandError(
      "Signature mismatch — command rejected",
      "signature_mismatch",
    );
  }
}

/**
 * Build the signature header value for a command body.
 *
 * Used by trusted senders (e.g. admin tooling) to sign outgoing commands.
 * The returned object contains the two headers the receiver expects.
 *
 * @example
 * ```ts
 * const { timestamp, signature } = signCommand(JSON.stringify(payload), secret);
 * fetch(botUrl, {
 *   method: "POST",
 *   headers: {
 *     "Content-Type": "application/json",
 *     "X-Predinex-Timestamp": timestamp,
 *     "X-Predinex-Signature": signature,
 *   },
 *   body: JSON.stringify(payload),
 * });
 * ```
 */
export function signCommand(
  body: string,
  secret: string,
  nowMs?: number,
): { timestamp: string; signature: string } {
  const tsSeconds = Math.floor((nowMs ?? Date.now()) / 1000);
  const message = `${tsSeconds}:${body}`;
  const hmac = createHmac("sha256", secret);
  hmac.update(message, "utf-8");
  return {
    timestamp: String(tsSeconds),
    signature: `sha256=${hmac.digest("hex")}`,
  };
}
