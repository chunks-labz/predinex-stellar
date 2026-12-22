/**
 * Structured logger for the settlement bot.
 *
 * Outputs JSON-formatted log lines to stdout/stderr so they are easily parsed
 * by log aggregators (Datadog, Logtail, etc.).
 *
 * Every line includes the active correlation ID (inherited from the API request
 * that enqueued the job, or generated once per settlement cycle), so API and
 * worker logs can be joined on a single ID. See docs/LOGGING.md.
 *
 * Format:
 *   { "ts": "<ISO-8601>", "level": "info", "service": "predinex-settlement-bot",
 *     "msg": "...", "correlationId": "...", "traceId": "...", ...fields }
 */

import type { LogLevel } from "./config.js";
import { getActiveSpanContext } from "./tracing.js";

const LEVELS: Record<LogLevel, number> = {
  debug: 0,
  info: 1,
  warn: 2,
  error: 3,
};

const SERVICE_NAME = "predinex-settlement-bot";

let currentLevel: LogLevel = "info";

export function setLogLevel(level: LogLevel): void {
  currentLevel = level;
}

const REDACTED = "[REDACTED]";
const SENSITIVE_KEY = /(?:secret|token|password|authorization|api[_-]?key|private[_-]?key|bot_secret_key|webhook_secret|oracle_secret|signature)/i;
// Matches common secret-like token formats (Stellar secret keys, bearer tokens, long hex/base64ish blobs).
const SENSITIVE_VALUE_PATTERNS: RegExp[] = [
  /\bS[A-Z2-7]{55}\b/g, // Stellar secret key
  /\bBearer\s+[A-Za-z0-9._\-~+/]+=*\b/gi,
  /\b(?:sk|rk|whsec)_[A-Za-z0-9_\-]{16,}\b/g,
];

function redactString(value: string): string {
  let out = value;
  for (const pattern of SENSITIVE_VALUE_PATTERNS) {
    out = out.replace(pattern, (m) => (m.toLowerCase().startsWith("bearer ") ? "Bearer [REDACTED]" : REDACTED));
  }
  // Redact key=value / key: value pairs inside free-form strings.
  out = out.replace(/(["']?(?:secret|token|password|authorization|api[_-]?key|private[_-]?key|signature)["']?\s*[:=]\s*)(["']?)([^\s,"'&]+)(["']?)/gi,
    (_m, p1, q1, _v, q2) => `${p1}${q1}${REDACTED}${q2}`);
  return out;
}

function redactValue(value: unknown, keyHint?: string, seen?: WeakSet<object>): unknown {
  if (keyHint && SENSITIVE_KEY.test(keyHint)) return REDACTED;
  if (typeof value === "string") return redactString(value);
  if (typeof value === "bigint") return value.toString();
  if (value === null || typeof value !== "object") return value;
  if (seen?.has(value as object)) return "[Circular]";
  const nextSeen = seen ?? new WeakSet<object>();
  nextSeen.add(value as object);
  if (Array.isArray(value)) return value.map((v) => redactValue(v, undefined, nextSeen));
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
    out[k] = redactValue(v, k, nextSeen);
  }
  return out;
}

function serializableReplacer(_key: string, value: unknown): unknown {
  return typeof value === "bigint" ? value.toString() : value;
}

function emit(
  level: LogLevel,
  msg: string,
  fields?: Record<string, unknown>,
): void {
  if (LEVELS[level] < LEVELS[currentLevel]) return;

  const spanCtx = getActiveSpanContext();
  const safeFields = fields ? (redactValue(fields) as Record<string, unknown>) : undefined;
  const entry: Record<string, unknown> = {
    ...safeFields,
    ts: new Date().toISOString(),
    level,
    service: SERVICE_NAME,
    msg: redactString(msg),
    ...(spanCtx
      ? {
          correlationId: spanCtx.correlationId,
          traceId: spanCtx.traceId,
          spanId: spanCtx.spanId,
        }
      : {}),
  };

  let line: string;
  try {
    line = JSON.stringify(entry, serializableReplacer);
  } catch {
    line = JSON.stringify({
      ts: entry.ts,
      level,
      service: SERVICE_NAME,
      msg: entry.msg,
      ...(spanCtx
        ? {
            correlationId: spanCtx.correlationId,
            traceId: spanCtx.traceId,
            spanId: spanCtx.spanId,
          }
        : {}),
      logSerializationError: true,
    });
  }

  if (level === "error" || level === "warn") {
    process.stderr.write(line + "\n");
  } else {
    process.stdout.write(line + "\n");
  }
}

/** Extracts a log-safe error shape without leaking non-enumerable details. */
export function serializeError(error: unknown): Record<string, unknown> {
  if (error instanceof Error) {
    const out: Record<string, unknown> = {
      error: redactString(error.message),
      errorName: error.name,
    };
    if (error.stack) out.stack = redactString(error.stack);
    // Preserve common safe metadata (e.g. HTTP status) without leaking secrets.
    const anyErr = error as unknown as Record<string, unknown>;
    for (const k of ["code", "status", "statusCode", "name"]) {
      if (k in anyErr && typeof anyErr[k] !== "object") out[k] = redactValue(anyErr[k], k);
    }
    return out;
  }
  if (typeof error === "object" && error !== null) {
    return redactValue(error) as Record<string, unknown>;
  }
  return { error: redactString(String(error)) };
}

export const logger = {
  debug(msg: string, fields?: Record<string, unknown>): void {
    emit("debug", msg, fields);
  },
  info(msg: string, fields?: Record<string, unknown>): void {
    emit("info", msg, fields);
  },
  warn(msg: string, fields?: Record<string, unknown>): void {
    emit("warn", msg, fields);
  },
  error(msg: string, fields?: Record<string, unknown>): void {
    emit("error", msg, fields);
  },
};
