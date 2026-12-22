/**
 * Health check HTTP server for orchestrator monitoring.
 *
 * Exposes lightweight health and metrics endpoints over Node's built-in
 * `http` module (no framework dependency needed):
 *
 *   GET /healthz         - liveness probe (canonical Kubernetes path, #1429).
 *                           Always 200 while the process is responding to
 *                           requests. Use this for container/orchestrator
 *                           restart decisions.
 *
 *   GET /readyz          - readiness probe (canonical Kubernetes path, #1429).
 *                           200 if the bot can reach the Stellar RPC, 503
 *                           otherwise. Use this to gate traffic / mark the
 *                           pod "not ready".
 *
 *   GET /health/live     - legacy liveness alias (kept for backwards compat).
 *   GET /health/ready    - legacy readiness alias (kept for backwards compat).
 *   GET /health/metrics  - basic operational metrics as JSON: last settlement
 *                           time, pending pool count, error count, and
 *                           poll-loop status.
 *   GET /health          - operator-facing health summary (same shape as metrics
 *                           plus readiness status hint).
 *   POST /command        - operator command endpoint (supports `health` command)
 *                           with per-user rate limiting and argument validation.
 *
 *   GET /metrics           - Prometheus text-format Soroban RPC counters
 *                           and latency histogram.
 *
 * The port is configurable via HEALTH_CHECK_PORT (default 3000). The whole
 * server can be disabled via HEALTH_CHECK_ENABLED=false.
 */

import http from "node:http";
import { createHash } from "node:crypto";
import type { Poller } from "./poller.js";
import { logger } from "./logger.js";
import { renderRpcMetrics } from "./rpc-metrics.js";
import { withWorkerSpan } from "./tracing.js";

function sendJson(res: http.ServerResponse, statusCode: number, body: unknown): void {
  const payload = JSON.stringify(body);
  res.writeHead(statusCode, {
    "content-type": "application/json; charset=utf-8",
    "content-length": Buffer.byteLength(payload),
  });
  res.end(payload);
}

const COMMAND_RATE_LIMIT_WINDOW_MS = 60_000;
const COMMAND_RATE_LIMIT_MAX = 30;

interface CommandRateLimitState {
  count: number;
  resetAt: number;
}

export class HealthServer {
  private readonly poller: Poller;
  private readonly port: number;
  private readonly commandSecret: string | null;
  private server: http.Server | null = null;
  private _boundPort: number | null = null;
  private readonly commandRateLimits = new Map<string, CommandRateLimitState>();

  constructor(poller: Poller, port: number, commandSecret: string | null = null) {
    this.poller = poller;
    this.port = port;
    this.commandSecret = commandSecret;
  }

  /** The port actually bound after start() resolves (useful when port 0 was requested). */
  get boundPort(): number | null {
    return this._boundPort;
  }

  /**
   * Starts listening on the configured port. Resolves once the server is
   * bound, or rejects if binding fails (e.g. port already in use).
   */
  start(): Promise<void> {
    return new Promise((resolve, reject) => {
      this.server = http.createServer((req, res) => {
        void this.handleRequest(req, res);
      });

      this.server.once("error", (err) => {
        logger.error("Health check server failed to start", {
          port: this.port,
          error: String(err),
        });
        reject(err);
      });

      this.server.listen(this.port, () => {
        const address = this.server?.address();
        this._boundPort = typeof address === "object" && address ? address.port : this.port;
        logger.info("Health check server listening", { port: this._boundPort });
        resolve();
      });
    });
  }

  /**
   * Stops the server, allowing in-flight requests to finish. Resolves once
   * fully closed.
   */
  stop(): Promise<void> {
    return new Promise((resolve) => {
      if (!this.server) {
        resolve();
        return;
      }
      this.server.close(() => {
        logger.info("Health check server stopped");
        resolve();
      });
    });
  }

  private async handleRequest(
    req: http.IncomingMessage,
    res: http.ServerResponse,
  ): Promise<void> {
    const url = new URL(req.url ?? "/", `http://localhost:${this.port}`);
    const startedAt = Date.now();

    await withWorkerSpan(
      "bot.http_request",
      async (spanCtx) => {
        res.setHeader("X-Correlation-ID", spanCtx.correlationId);
        res.setHeader("X-Request-ID", spanCtx.correlationId);

        try {
          switch (url.pathname) {
        // ── Liveness ───────────────────────────────────────────────────────
        // /healthz is the canonical Kubernetes liveness path (#1429).
        // /health/live is kept for backwards compatibility.
        case "/healthz":
        case "/health/live":
          this.assertMethod(req, res, ["GET"]);
          if (res.writableEnded) return;
          sendJson(res, 200, { status: "ok" });
          return;

        // ── Readiness ──────────────────────────────────────────────────────
        // /readyz is the canonical Kubernetes readiness path (#1429).
        // /health/ready is kept for backwards compatibility.
        case "/readyz":
        case "/health/ready": {
          this.assertMethod(req, res, ["GET"]);
          if (res.writableEnded) return;
          const health = await this.poller.checkReadiness();
          if (health.healthy) {
            sendJson(res, 200, {
              status: "ok",
              rpc: { connected: true, latestLedger: health.latestLedger },
            });
          } else {
            sendJson(res, 503, {
              status: "unavailable",
              rpc: { connected: false, error: health.error },
            });
          }
          return;
        }

        case "/health/metrics":
          this.assertMethod(req, res, ["GET"]);
          if (res.writableEnded) return;
          sendJson(res, 200, this.poller.getMetrics());
          return;

        case "/health": {
          this.assertMethod(req, res, ["GET"]);
          if (res.writableEnded) return;
          const health = await this.poller.checkReadiness();
          sendJson(res, 200, {
            status: health.healthy ? "ok" : "degraded",
            rpc: health.healthy
              ? { connected: true, latestLedger: health.latestLedger }
              : { connected: false, error: health.error },
            metrics: this.poller.getMetrics(),
          });
          return;
        }

        case "/command":
          this.assertMethod(req, res, ["POST"]);
          if (res.writableEnded) return;
          await this.handleCommand(req, res);
          return;

        case "/metrics": {
          const payload = renderRpcMetrics();
          res.writeHead(200, {
            "content-type": "text/plain; version=0.0.4; charset=utf-8",
            "content-length": Buffer.byteLength(payload),
          });
          res.end(payload);
          return;
        }

        default:
          sendJson(res, 404, {
            status: "not_found",
            error: "Unknown endpoint. Supported: GET /health, GET /healthz, GET /readyz, GET /health/metrics, POST /command",
          });
          return;
          }
        } catch (err) {
          logger.error("Health check request failed", {
            path: url.pathname,
            error: String(err),
          });
          sendJson(res, 500, { status: "error", error: "Internal server error" });
        } finally {
          logger.info("health_http_request", {
            method: req.method ?? "GET",
            path: url.pathname,
            statusCode: res.statusCode,
            durationMs: Date.now() - startedAt,
          });
        }
      },
      {
        parentContext: req.headers,
        attributes: { "http.method": req.method ?? "GET", "url.path": url.pathname },
      },
    );
  }

  private assertMethod(req: http.IncomingMessage, res: http.ServerResponse, allowed: string[]): void {
    const method = (req.method ?? "GET").toUpperCase();
    if (allowed.includes(method)) return;
    sendJson(res, 405, {
      status: "method_not_allowed",
      error: `Method ${method} is not allowed. Allowed: ${allowed.join(", ")}`,
    });
  }

  private getCommandUserId(req: http.IncomingMessage): string | null {
    const raw = req.headers["x-operator-id"];
    const value = Array.isArray(raw) ? raw[0] : raw;
    if (typeof value !== "string") return null;
    const trimmed = value.trim();
    if (!trimmed) return null;
    // Bound length to keep the rate-limit key stable and avoid abuse.
    if (trimmed.length > 128) return null;
    return trimmed;
  }

  private checkCommandRateLimit(userId: string, now = Date.now()): { allowed: boolean; remaining: number; resetMs: number } {
    // Opportunistic cleanup of expired entries to keep memory bounded.
    if (this.commandRateLimits.size > 1000) {
      for (const [key, state] of this.commandRateLimits) {
        if (now >= state.resetAt) this.commandRateLimits.delete(key);
      }
    }

    const key = createHash("sha256").update(userId).digest("hex").slice(0, 32);
    const existing = this.commandRateLimits.get(key);
    if (!existing || now >= existing.resetAt) {
      this.commandRateLimits.set(key, { count: 1, resetAt: now + COMMAND_RATE_LIMIT_WINDOW_MS });
      return { allowed: true, remaining: COMMAND_RATE_LIMIT_MAX - 1, resetMs: COMMAND_RATE_LIMIT_WINDOW_MS };
    }
    if (existing.count >= COMMAND_RATE_LIMIT_MAX) {
      return { allowed: false, remaining: 0, resetMs: Math.max(0, existing.resetAt - now) };
    }
    existing.count += 1;
    return { allowed: true, remaining: COMMAND_RATE_LIMIT_MAX - existing.count, resetMs: Math.max(0, existing.resetAt - now) };
  }

  private readRawBody(req: http.IncomingMessage, maxBytes = 4096): Promise<string> {
    return new Promise((resolve, reject) => {
      const chunks: Buffer[] = [];
      let total = 0;
      req.on("data", (chunk: Buffer) => {
        total += chunk.length;
        if (total > maxBytes) {
          reject(new Error("Request body too large"));
          req.destroy();
          return;
        }
        chunks.push(chunk);
      });
      req.on("end", () => {
        resolve(chunks.length === 0 ? "" : Buffer.concat(chunks).toString("utf-8"));
      });
      req.on("error", reject);
    });
  }

  private async handleCommand(req: http.IncomingMessage, res: http.ServerResponse): Promise<void> {
    const userId = this.getCommandUserId(req);
    if (!userId) {
      sendJson(res, 400, {
        status: "invalid_argument",
        error: "Missing or invalid 'x-operator-id' header. Provide a non-empty operator identifier (max 128 chars).",
      });
      return;
    }

    const limit = this.checkCommandRateLimit(userId);
    if (!limit.allowed) {
      res.setHeader("Retry-After", Math.ceil(limit.resetMs / 1000));
      sendJson(res, 429, {
        status: "rate_limited",
        error: "Too many commands for this operator. Please retry later.",
        retryAfterMs: limit.resetMs,
      });
      return;
    }

    let rawBody: string;
    try {
      rawBody = await this.readRawBody(req);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      const isSize = msg.includes("too large");
      sendJson(res, isSize ? 413 : 400, {
        status: "invalid_argument",
        error: isSize ? "Request body too large (max 4096 bytes)." : "Failed to read request body.",
      });
      return;
    }

    // Verify signed command against unparsed raw body bytes BEFORE JSON.parse (#1761).
    if (this.commandSecret) {
      try {
        const tsHeader = req.headers["x-predinex-timestamp"];
        const sigHeader = req.headers["x-predinex-signature"];
        verifySignedCommand({
          body: rawBody,
          timestamp: Array.isArray(tsHeader) ? tsHeader[0] : tsHeader,
          signature: Array.isArray(sigHeader) ? sigHeader[0] : sigHeader,
          secret: this.commandSecret,
        });
      } catch (err) {
        if (err instanceof SignedCommandError) {
          sendJson(res, 401, {
            status: "unauthorized",
            reason: err.reason,
            error: err.message,
          });
          return;
        }
        throw err;
      }
    }

    let body: unknown;
    try {
      body = rawBody === "" ? {} : JSON.parse(rawBody);
    } catch {
      sendJson(res, 400, {
        status: "invalid_argument",
        error: "Request body must be valid JSON.",
      });
      return;
    }

    if (body === null || typeof body !== "object" || Array.isArray(body)) {
      sendJson(res, 400, {
        status: "invalid_argument",
        error: "Request body must be a JSON object.",
      });
      return;
    }

    const payload = body as Record<string, unknown>;
    const command = payload.command;
    if (typeof command !== "string" || command.trim() === "") {
      sendJson(res, 400, {
        status: "invalid_argument",
        error: "Missing required field 'command' (string). Supported commands: health.",
      });
      return;
    }

    const normalized = command.trim().toLowerCase();
    switch (normalized) {
      case "health": {
        // Accept only known optional args to keep the contract strict.
        const allowedKeys = new Set(["command", "verbose"]);
        for (const key of Object.keys(payload)) {
          if (!allowedKeys.has(key)) {
            sendJson(res, 400, {
              status: "invalid_argument",
              error: `Unknown argument '${key}'. Allowed arguments: command, verbose.`,
            });
            return;
          }
        }
        if ("verbose" in payload && typeof payload.verbose !== "boolean") {
          sendJson(res, 400, {
            status: "invalid_argument",
            error: "Invalid argument 'verbose': expected a boolean.",
          });
          return;
        }

        const verbose = payload.verbose === true;
        const readiness = await this.poller.checkReadiness();
        const metrics = this.poller.getMetrics();
        sendJson(res, 200, {
          status: "ok",
          command: "health",
          operator: userId,
          health: {
            status: readiness.healthy ? "ok" : "degraded",
            rpc: readiness.healthy
              ? { connected: true, latestLedger: readiness.latestLedger }
              : { connected: false, error: readiness.error },
          },
          ...(verbose ? { metrics } : { metrics: { running: metrics.running, cycleCount: metrics.cycleCount, pendingPoolsCount: metrics.pendingPoolsCount, errorCount: metrics.errorCount } }),
        });
        return;
      }
      default:
        sendJson(res, 400, {
          status: "invalid_argument",
          error: `Unknown command '${command}'. Supported commands: health.`,
        });
        return;
    }
  }
}
