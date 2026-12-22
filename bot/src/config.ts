/**
 * Bot configuration loaded from environment variables.
 *
 * All required variables are validated at startup. The process exits
 * immediately with a descriptive error if any required variable is missing
 * or malformed.
 */

import { Keypair, Networks } from "@stellar/stellar-sdk";
import "dotenv/config";
import { logger } from "./logger.js";

export type LogLevel = "debug" | "info" | "warn" | "error";

export interface BotConfig {
  // Network
  rpcUrl: string;
  networkPassphrase: string;
  network: "testnet" | "mainnet";
  /**
   * Whether the Soroban RPC client may connect over plain HTTP.
   * Defaults to false unless rpcUrl itself is an http:// URL (e.g. a local
   * standalone node), or ALLOW_HTTP is explicitly set.
   */
  allowHttp: boolean;

  // Contract
  contractId: string;

  // Bot wallet
  botSecretKey: string;
  botPublicKey: string;

  // Polling
  pollIntervalMs: number;
  batchSize: number;

  /** Default budget for every outbound upstream call. */
  upstreamTimeoutMs?: number;
  /** Optional RPC-specific override. */
  rpcTimeoutMs?: number;
  /** Maximum concurrent in-flight RPC requests/subscriptions made by the bot. */
  rpcMaxConcurrentRequests: number;

  /** Max pools per settle_pools transaction (1-â€“50). */
  settleBatchSize: number;

  // Settlement
  dryRun: boolean;
  autoSettleEnabled: boolean;
  defaultWinningOutcome: number;

  // Incentives
  /** Volume bonus percentage (0â€“100) applied to calculateVolumeBonus. */
  volumeBonusPercent: number;

  // Dispute SLA alerting
  /** Enable the disputed-pool SLA monitor. */
  disputeSlaEnabled: boolean;
  /** Max age (seconds) for a disputed pool before alerting. */
  disputeSlaSeconds: number;

  // Oracle resolution
  /** Base URL of the external resolution oracle (e.g. https://oracle.example.com). Null = disabled. */
  oracleUrl: string | null;
  /** Bearer token sent as Authorization header to the oracle. Null = no auth. */
  oracleSecret: string | null;
  /** Tokens refilled per second for each oracle provider origin. */
  oracleRequestsPerSecond: number;
  /** Initial token bucket capacity for each oracle provider origin. */
  oracleRateLimitBurst: number;
  /** Maximum simultaneous requests to one oracle provider origin. */
  oracleMaxConcurrency: number;
  /** Whether requests over the current provider budget wait or fail immediately. */
  oracleRateLimitMode: "wait" | "reject";
  /** Total attempts for transient oracle failures, including the first attempt. */
  oracleRetryMaxAttempts: number;
  oracleRetryBaseDelayMs: number;
  oracleRetryMaxDelayMs: number;
  oracleRequestTimeoutMs: number;
  /**
   * When true, pools whose outcome could not be resolved by the oracle or
   * on-chain data fall back to defaultWinningOutcome.
   * When false (the default), unresolvable pools are skipped â€” more safe for production.
   */
  oracleFallbackToDefault: boolean;

  // Transaction polling
  txPollIntervalMs: number;
  txPollMaxAttempts: number;

  // Retry
  maxRetries: number;
  retryBaseDelayMs: number;
  /** Maximum Stellar RPC retries allowed within rpcRetryBudgetWindowMs (#1763). */
  rpcRetryBudgetMax?: number;
  /** Sliding window length in ms for the Stellar RPC retry budget (#1763). */
  rpcRetryBudgetWindowMs?: number;

  // Notifications
  webhookUrl: string | null;
  webhookSecret: string | null;
  /** Optional friendly label for webhook delivery alerts. */
  webhookConsumerName?: string;
  webhookFailureThreshold?: number;
  webhookFailureWindowMs?: number;
  /** Timeout in milliseconds for a single webhook delivery attempt. */
  webhookTimeoutMs: number;
  /** Total webhook delivery attempts, including the first. */
  webhookMaxRetries: number;
  /** Base delay (ms) for webhook retry exponential backoff. */
  webhookRetryBaseDelayMs: number;

  // Logging
  logLevel: LogLevel;

  // Health check
  healthCheckEnabled: boolean;
  healthCheckPort: number;

  /**
   * Optional HMAC-SHA256 secret used to verify signed admin commands.
   * When set, any privileged command the bot receives must carry a valid
   * X-Predinex-Signature header; commands without a valid signature are
   * rejected before any action is taken.
   * Leave null to disable signed-command verification (not recommended
   * for production deployments that expose a control endpoint).
   */
  botCommandSecret: string | null;
}

function requireEnv(name: string, errors: string[]): string {
  const value = process.env[name];
  if (!value || value.trim() === "") {
    errors.push(`Missing required environment variable: ${name}`);
    return "";
  }
  return value.trim();
}

function optionalEnv(name: string, fallback: string): string {
  return (process.env[name] ?? fallback).trim();
}

function parsePositiveInt(value: string, name: string, errors: string[]): number {
  const n = parseInt(value, 10);
  if (isNaN(n) || n <= 0) {
    errors.push(`Environment variable ${name}="${value}" must be a positive integer`);
    return 0;
  }
  return n;
}

function parseSettleBatchSize(value: string, errors: string[]): number {
  const n = parseInt(value, 10);
  if (isNaN(n) || n < 1 || n > 50) {
    errors.push(`SETTLE_BATCH_SIZE="${value}" must be an integer between 1 and 50`);
    return 20;
  }
  return n;
}

function parseLogLevel(value: string): LogLevel {
  if (["debug", "info", "warn", "error"].includes(value)) {
    return value as LogLevel;
  }
  logger.warn("config_unknown_log_level", { value, fallback: "info" });
  return "info";
}

function validateContractId(id: string, errors: string[]): void {
  if (!id) return;
  if (!id.startsWith("C") || id.length !== 56) {
    errors.push(`CONTRACT_ID="${id}" does not look like a valid Stellar contract strkey (should start with 'C' and be 56 chars)`);
    return;
  }
  if (!/^[C][A-Z2-7]{55}$/.test(id)) {
    errors.push(`CONTRACT_ID="${id}" contains invalid base32 characters (must be A-Z, 2-7)`);
  }
}

export function deriveBotPublicKey(secretKey: string): string {
  try {
    return Keypair.fromSecret(secretKey).publicKey();
  } catch {
    return "G" + "A".repeat(55);
  }
}

function validateSecretKey(key: string, errors: string[]): void {
  if (!key) return;
  if (!key.startsWith("S") || key.length !== 56) {
    errors.push(`BOT_SECRET_KEY does not look like a valid Stellar secret key (should start with 'S' and be 56 chars)`);
  }
}

export function loadConfig(): BotConfig {
  const errors: string[] = [];
  const rpcUrl = requireEnv("STELLAR_RPC_URL", errors);
  const rawNetwork = optionalEnv("STELLAR_NETWORK", "testnet").toLowerCase();
  if (rawNetwork !== "testnet" && rawNetwork !== "mainnet") {
    errors.push(`STELLAR_NETWORK must be "testnet" or "mainnet", got "${rawNetwork}"`);
  }
  const network = rawNetwork as "testnet" | "mainnet";
  const networkPassphrase =
    network === "mainnet" ? Networks.PUBLIC : Networks.TESTNET;

  const allowHttpEnv = process.env["ALLOW_HTTP"];
  const allowHttp =
    allowHttpEnv !== undefined
      ? allowHttpEnv.trim().toLowerCase() === "true"
      : rpcUrl.startsWith("http://");

  const contractId = requireEnv("CONTRACT_ID", errors);
  validateContractId(contractId, errors);

  const botSecretKey = requireEnv("BOT_SECRET_KEY", errors);
  validateSecretKey(botSecretKey, errors);
  const botPublicKey = deriveBotPublicKey(botSecretKey);

  const pollIntervalMs = parsePositiveInt(optionalEnv("POLL_INTERVAL_MS", "300000"), "POLL_INTERVAL_MS", errors);
  const batchSize = parsePositiveInt(optionalEnv("BATCH_SIZE", "100"), "BATCH_SIZE", errors);
  const upstreamTimeoutMs = parsePositiveInt(optionalEnv("UPSTREAM_TIMEOUT_MS", "15000"), "UPSTREAM_TIMEOUT_MS", errors);
  const rpcTimeoutMs = parsePositiveInt(optionalEnv("RPC_TIMEOUT_MS", String(upstreamTimeoutMs)), "RPC_TIMEOUT_MS", errors);
  const rpcMaxConcurrentRequests = parsePositiveInt(
    optionalEnv("RPC_MAX_CONCURRENT_REQUESTS", "4"),
    "RPC_MAX_CONCURRENT_REQUESTS",
    errors,
  );
  if (batchSize > 100) {
    logger.warn("config_batch_size_clamped", {
      batchSize,
      maxBatchSize: 100,
    });
  }

  const settleBatchSize = parseSettleBatchSize(optionalEnv("SETTLE_BATCH_SIZE", "20"), errors);

  const dryRun = optionalEnv("DRY_RUN", "false").toLowerCase() === "true";
  const autoSettleEnabled =
    optionalEnv("AUTO_SETTLE_ENABLED", "false").toLowerCase() === "true";
  const defaultWinningOutcome = parseInt(
    optionalEnv("DEFAULT_WINNING_OUTCOME", "0"),
    10,
  );
  if (isNaN(defaultWinningOutcome) || defaultWinningOutcome < 0) {
    errors.push(`DEFAULT_WINNING_OUTCOME must be a non-negative integer`);
  }

  // Volume bonus percentage: non-negative integer between 0 and 100
  const volumeBonusPercent = parseInt(
    optionalEnv("VOLUME_BONUS_PERCENT", "2"),
    10,
  );
  if (isNaN(volumeBonusPercent) || volumeBonusPercent < 0 || volumeBonusPercent > 100) {
    errors.push(`VOLUME_BONUS_PERCENT must be an integer between 0 and 100`);
  }

  // Dispute SLA monitor: alerts when a pool stays disputed longer than threshold.
  const disputeSlaEnabled =
    optionalEnv("DISPUTE_SLA_ENABLED", "true").toLowerCase() === "true";
  const disputeSlaSeconds = parsePositiveInt(
    optionalEnv("DISPUTE_SLA_SECONDS", String(24 * 60 * 60)),
    "DISPUTE_SLA_SECONDS",
    errors,
  );

  const oracleUrl = process.env["ORACLE_URL"]?.trim() || null;
  const oracleSecret = process.env["ORACLE_SECRET"]?.trim() || null;
  const oracleFallbackToDefault =
    optionalEnv("ORACLE_FALLBACK_TO_DEFAULT", "false").toLowerCase() ===
    "true";
  const oracleRequestsPerSecond = parsePositiveInt(
    optionalEnv("ORACLE_REQUESTS_PER_SECOND", "5"),
    "ORACLE_REQUESTS_PER_SECOND",
    errors,
  );
  const oracleRateLimitBurst = parsePositiveInt(
    optionalEnv("ORACLE_RATE_LIMIT_BURST", "5"),
    "ORACLE_RATE_LIMIT_BURST",
    errors,
  );
  const oracleMaxConcurrency = parsePositiveInt(
    optionalEnv("ORACLE_MAX_CONCURRENCY", "2"),
    "ORACLE_MAX_CONCURRENCY",
    errors,
  );
  const rawOracleRateLimitMode = optionalEnv("ORACLE_RATE_LIMIT_MODE", "wait").toLowerCase();
  if (rawOracleRateLimitMode !== "wait" && rawOracleRateLimitMode !== "reject") {
    errors.push('ORACLE_RATE_LIMIT_MODE must be "wait" or "reject"');
  }
  const oracleRateLimitMode = rawOracleRateLimitMode === "reject" ? "reject" : "wait";
  const oracleRetryMaxAttempts = parsePositiveInt(
    optionalEnv("ORACLE_RETRY_MAX_ATTEMPTS", "3"),
    "ORACLE_RETRY_MAX_ATTEMPTS",
    errors,
  );
  const oracleRetryBaseDelayMs = parsePositiveInt(
    optionalEnv("ORACLE_RETRY_BASE_DELAY_MS", "500"),
    "ORACLE_RETRY_BASE_DELAY_MS",
    errors,
  );
  const oracleRetryMaxDelayMs = parsePositiveInt(
    optionalEnv("ORACLE_RETRY_MAX_DELAY_MS", "10000"),
    "ORACLE_RETRY_MAX_DELAY_MS",
    errors,
  );
  if (oracleRetryMaxDelayMs < oracleRetryBaseDelayMs) {
    errors.push("ORACLE_RETRY_MAX_DELAY_MS must be greater than or equal to ORACLE_RETRY_BASE_DELAY_MS");
  }
  const oracleRequestTimeoutMs = parsePositiveInt(
    optionalEnv("ORACLE_REQUEST_TIMEOUT_MS", "10000"),
    "ORACLE_REQUEST_TIMEOUT_MS",
    errors,
  );

  const txPollIntervalMs = parsePositiveInt(optionalEnv("TX_POLL_INTERVAL_MS", "3000"), "TX_POLL_INTERVAL_MS", errors);
  const txPollMaxAttempts = parsePositiveInt(optionalEnv("TX_POLL_MAX_ATTEMPTS", "30"), "TX_POLL_MAX_ATTEMPTS", errors);

  const maxRetries = parsePositiveInt(optionalEnv("MAX_RETRIES", "3"), "MAX_RETRIES", errors);
  const retryBaseDelayMs = parsePositiveInt(optionalEnv("RETRY_BASE_DELAY_MS", "1000"), "RETRY_BASE_DELAY_MS", errors);
  const rpcRetryBudgetMax = parsePositiveInt(optionalEnv("RPC_RETRY_BUDGET_MAX", "30"), "RPC_RETRY_BUDGET_MAX", errors);
  const rpcRetryBudgetWindowMs = parsePositiveInt(
    optionalEnv("RPC_RETRY_BUDGET_WINDOW_MS", "60000"),
    "RPC_RETRY_BUDGET_WINDOW_MS",
    errors,
  );

  const webhookUrl = process.env["WEBHOOK_URL"]?.trim() || null;
  if (webhookUrl !== null) {
    try {
      new URL(webhookUrl);
    } catch {
      errors.push(`WEBHOOK_URL="${webhookUrl}" is not a valid URL`);
    }
  }

  const webhookSecret = process.env["WEBHOOK_SECRET"]?.trim() || null;
  if (webhookSecret !== null && webhookSecret.length < 16) {
    errors.push(`WEBHOOK_SECRET must be at least 16 characters long`);
  }
  const webhookConsumerName = optionalEnv("WEBHOOK_CONSUMER_NAME", "");
  const webhookFailureThreshold = parsePositiveInt(
    optionalEnv("WEBHOOK_FAILURE_ALERT_THRESHOLD", "5"),
    "WEBHOOK_FAILURE_ALERT_THRESHOLD",
    errors,
  );
  const webhookFailureWindowSeconds = parsePositiveInt(
    optionalEnv("WEBHOOK_FAILURE_WINDOW_SECONDS", "900"),
    "WEBHOOK_FAILURE_WINDOW_SECONDS",
    errors,
  );
  const webhookFailureWindowMs = webhookFailureWindowSeconds * 1000;
  const webhookTimeoutMs = parsePositiveInt(optionalEnv("WEBHOOK_TIMEOUT_MS", "10000"), "WEBHOOK_TIMEOUT_MS", errors);
  const webhookMaxRetries = parsePositiveInt(
    optionalEnv("WEBHOOK_MAX_RETRIES", "3"),
    "WEBHOOK_MAX_RETRIES",
    errors,
  );
  const webhookRetryBaseDelayMs = parsePositiveInt(
    optionalEnv("WEBHOOK_RETRY_BASE_DELAY_MS", "1000"),
    "WEBHOOK_RETRY_BASE_DELAY_MS",
    errors,
  );
  const logLevel = parseLogLevel(optionalEnv("LOG_LEVEL", "info"));

  // Signed-command secret: optional, but strongly recommended in production.
  const botCommandSecret = process.env["BOT_COMMAND_SECRET"]?.trim() || null;
  if (botCommandSecret !== null && botCommandSecret.length < 16) {
    errors.push(`BOT_COMMAND_SECRET must be at least 16 characters long`);
  }

  const healthCheckEnabled =
    optionalEnv("HEALTH_CHECK_ENABLED", "true").toLowerCase() === "true";
  const healthCheckPort = parsePositiveInt(optionalEnv("HEALTH_CHECK_PORT", "3000"), "HEALTH_CHECK_PORT", errors);

  if (rpcUrl) {
    try {
      new URL(rpcUrl);
    } catch {
      errors.push(`STELLAR_RPC_URL="${rpcUrl}" is not a valid URL`);
    }
  }

  // "or missing callback URL" rule from the issue description:
  if (webhookUrl === null && webhookSecret !== null) {
    errors.push(`WEBHOOK_URL is required when WEBHOOK_SECRET is set (missing callback URL)`);
  }

  if (errors.length > 0) {
    logger.error("config_validation_failed", { errors });
    process.exit(1);
  }

  return {
    rpcUrl,
    networkPassphrase,
    network,
    allowHttp,
    contractId,
    botSecretKey,
    botPublicKey,
    pollIntervalMs,
    batchSize: Math.min(batchSize, 100),
    upstreamTimeoutMs,
    rpcTimeoutMs,
    rpcMaxConcurrentRequests,
    settleBatchSize,
    dryRun,
    autoSettleEnabled,
    defaultWinningOutcome,
    volumeBonusPercent,
    disputeSlaEnabled,
    disputeSlaSeconds,
    oracleUrl,
    oracleSecret,
    oracleFallbackToDefault,
    oracleRequestsPerSecond,
    oracleRateLimitBurst,
    oracleMaxConcurrency,
    oracleRateLimitMode,
    oracleRetryMaxAttempts,
    oracleRetryBaseDelayMs,
    oracleRetryMaxDelayMs,
    oracleRequestTimeoutMs,
    txPollIntervalMs,
    txPollMaxAttempts,
    maxRetries,
    retryBaseDelayMs,
    rpcRetryBudgetMax,
    rpcRetryBudgetWindowMs,
    webhookUrl,
    webhookSecret,
    ...(webhookConsumerName ? { webhookConsumerName } : {}),
    webhookFailureThreshold,
    webhookFailureWindowMs,
    webhookTimeoutMs,
    webhookMaxRetries,
    webhookRetryBaseDelayMs,
    logLevel,
    healthCheckEnabled,
    healthCheckPort,
    botCommandSecret,
  };
}
