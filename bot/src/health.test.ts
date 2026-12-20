/**
 * Unit tests for the health check HTTP server.
 * Uses a minimal fake in place of Poller so we don't need a live Stellar RPC.
 */
import { describe, it, expect, beforeEach, afterEach } from "vitest";
import { HealthServer } from "./health.js";
import { observeRpcCall, renderRpcMetrics, resetRpcMetrics } from "./rpc-metrics.js";
import { signCommand } from "./signed-command.js";
import type { Poller } from "./poller.js";
import type { PollerMetrics } from "./types.js";

type ReadinessResult =
  | { healthy: true; latestLedger: number }
  | { healthy: false; error: string };

function makeFakePoller(overrides: {
  readiness?: ReadinessResult;
  metrics?: Partial<PollerMetrics>;
} = {}): Poller {
  const readiness: ReadinessResult = overrides.readiness ?? {
    healthy: true,
    latestLedger: 12345,
  };
  const metrics: PollerMetrics = {
    running: true,
    cycleCount: 3,
    lastSettlementAt: null,
    pendingPoolsCount: 0,
    errorCount: 0,
    trackedFailurePools: 0,
    ...overrides.metrics,
  };

  return {
    checkReadiness: async () => readiness,
    getMetrics: () => metrics,
  } as unknown as Poller;
}

describe("HealthServer", () => {
  let server: HealthServer;
  let baseUrl: string;

  afterEach(async () => {
    await server?.stop();
    resetRpcMetrics();
  });

  // ── Liveness probe (#1429) ─────────────────────────────────────────────────

  it("responds 200 on /healthz (canonical liveness probe)", async () => {
    server = new HealthServer(makeFakePoller(), 0);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await fetch(`${baseUrl}/healthz`);
    const body = await res.json();

    expect(res.status).toBe(200);
    expect(body.status).toBe("ok");
  });

  it("responds 200 on /health/live (legacy liveness alias)", async () => {
    server = new HealthServer(makeFakePoller(), 0);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await fetch(`${baseUrl}/health/live`);
    const body = await res.json();

    expect(res.status).toBe(200);
    expect(body.status).toBe("ok");
  });

  // ── Readiness probe (#1429) ────────────────────────────────────────────────

  it("responds 200 on /readyz when RPC is healthy (canonical readiness probe)", async () => {
    server = new HealthServer(
      makeFakePoller({ readiness: { healthy: true, latestLedger: 999 } }),
      0,
    );
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await fetch(`${baseUrl}/readyz`);
    const body = await res.json();

    expect(res.status).toBe(200);
    expect(body.rpc.connected).toBe(true);
    expect(body.rpc.latestLedger).toBe(999);
  });

  it("responds 503 on /readyz when RPC is unreachable", async () => {
    server = new HealthServer(
      makeFakePoller({
        readiness: { healthy: false, error: "connection refused" },
      }),
      0,
    );
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await fetch(`${baseUrl}/readyz`);
    const body = await res.json();

    expect(res.status).toBe(503);
    expect(body.rpc.connected).toBe(false);
    expect(body.rpc.error).toContain("connection refused");
  });

  it("responds 200 on /health/ready when RPC is healthy (legacy alias)", async () => {
    server = new HealthServer(
      makeFakePoller({ readiness: { healthy: true, latestLedger: 999 } }),
      0,
    );
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await fetch(`${baseUrl}/health/ready`);
    const body = await res.json();

    expect(res.status).toBe(200);
    expect(body.rpc.connected).toBe(true);
    expect(body.rpc.latestLedger).toBe(999);
  });

  it("responds 503 on /health/ready when RPC is unreachable (legacy alias)", async () => {
    server = new HealthServer(
      makeFakePoller({
        readiness: { healthy: false, error: "connection refused" },
      }),
      0,
    );
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await fetch(`${baseUrl}/health/ready`);
    const body = await res.json();

    expect(res.status).toBe(503);
    expect(body.rpc.connected).toBe(false);
    expect(body.rpc.error).toContain("connection refused");
  });

  // ── Metrics ────────────────────────────────────────────────────────────────

  it("returns metrics as JSON on /health/metrics", async () => {
    server = new HealthServer(
      makeFakePoller({
        metrics: {
          cycleCount: 42,
          lastSettlementAt: "2026-07-25T00:00:00.000Z",
          pendingPoolsCount: 7,
          errorCount: 2,
        },
      }),
      0,
    );
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await fetch(`${baseUrl}/health/metrics`);
    const body = await res.json();

    expect(res.status).toBe(200);
    expect(body.cycleCount).toBe(42);
    expect(body.lastSettlementAt).toBe("2026-07-25T00:00:00.000Z");
    expect(body.pendingPoolsCount).toBe(7);
    expect(body.errorCount).toBe(2);
  });

  it("exposes Prometheus RPC request and latency metrics on /metrics", async () => {
    await observeRpcCall("getAccount", async () => "account");
    await expect(
      observeRpcCall("simulateTransaction", async () => {
        throw new Error("RPC unavailable");
      }),
    ).rejects.toThrow("RPC unavailable");

    server = new HealthServer(makeFakePoller(), 0);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await fetch(`${baseUrl}/metrics`);
    const body = await res.text();

    expect(res.status).toBe(200);
    expect(res.headers.get("content-type")).toContain("text/plain");
    expect(body).toContain('predinex_rpc_requests_total{operation="getAccount",outcome="success"} 1');
    expect(body).toContain('predinex_rpc_requests_total{operation="simulateTransaction",outcome="error"} 1');
    expect(body).toContain('predinex_rpc_request_duration_seconds_bucket{operation="getAccount",le="+Inf"} 1');
    expect(renderRpcMetrics()).toBe(body);
  });

  it("responds 404 for unknown paths", async () => {
    server = new HealthServer(makeFakePoller(), 0);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await fetch(`${baseUrl}/nonexistent`);
    expect(res.status).toBe(404);
  });

  // ── Operator commands ──────────────────────────────────────────────────────

  async function postCommand(
    body: unknown,
    headers: Record<string, string> = { "x-operator-id": "operator-1" },
  ): Promise<Response> {
    return fetch(`${baseUrl}/command`, {
      method: "POST",
      headers: { "content-type": "application/json", ...headers },
      body: typeof body === "string" ? body : JSON.stringify(body),
    });
  }

  it("handles a valid health command and normalizes its name", async () => {
    server = new HealthServer(makeFakePoller(), 0);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await postCommand({ command: "  HEALTH  " });
    const body = await res.json();

    expect(res.status).toBe(200);
    expect(body).toMatchObject({
      status: "ok",
      command: "health",
      operator: "operator-1",
      health: { status: "ok", rpc: { connected: true, latestLedger: 12345 } },
    });
    expect(body.metrics).toEqual({
      running: true,
      cycleCount: 3,
      pendingPoolsCount: 0,
      errorCount: 0,
    });
  });

  it("includes extended metrics when verbose is true", async () => {
    server = new HealthServer(
      makeFakePoller({
        metrics: {
          cycleCount: 9,
          lastSettlementAt: "2026-07-25T00:00:00.000Z",
          pendingPoolsCount: 2,
          errorCount: 1,
          trackedFailurePools: 4,
        },
      }),
      0,
    );
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await postCommand({ command: "health", verbose: true });
    const body = await res.json();

    expect(res.status).toBe(200);
    expect(body.metrics).toMatchObject({
      cycleCount: 9,
      trackedFailurePools: 4,
      lastSettlementAt: "2026-07-25T00:00:00.000Z",
    });
  });

  it("reports degraded health when the RPC readiness check fails", async () => {
    server = new HealthServer(
      makeFakePoller({ readiness: { healthy: false, error: "connection refused" } }),
      0,
    );
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await postCommand({ command: "health" });
    const body = await res.json();

    expect(res.status).toBe(200);
    expect(body.health).toEqual({
      status: "degraded",
      rpc: { connected: false, error: "connection refused" },
    });
  });

  it("rejects missing, blank, or oversized operator IDs", async () => {
    server = new HealthServer(makeFakePoller(), 0);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const missing = await postCommand({ command: "health" }, {});
    const blank = await postCommand({ command: "health" }, { "x-operator-id": "   " });
    const oversized = await postCommand(
      { command: "health" },
      { "x-operator-id": "x".repeat(129) },
    );

    expect(missing.status).toBe(400);
    expect(blank.status).toBe(400);
    expect(oversized.status).toBe(400);
  });

  it("rejects malformed command payloads with clear errors", async () => {
    server = new HealthServer(makeFakePoller(), 0);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const malformed = await postCommand("not json");
    expect(malformed.status).toBe(400);
    expect(await malformed.json()).toMatchObject({
      error: "Request body must be valid JSON.",
    });

    for (const payload of [null, [], 42]) {
      const res = await postCommand(payload);
      expect(res.status).toBe(400);
      expect(await res.json()).toMatchObject({
        error: "Request body must be a JSON object.",
      });
    }

    const primitive = await postCommand('"health"');
    expect(primitive.status).toBe(400);
    expect(await primitive.json()).toMatchObject({
      error: "Request body must be a JSON object.",
    });

    for (const command of [undefined, "", "   ", 42]) {
      const res = await postCommand({ command });
      expect(res.status).toBe(400);
      expect(await res.json()).toMatchObject({
        error: expect.stringContaining("Missing required field 'command'"),
      });
    }
  });

  it("validates command names and arguments before executing", async () => {
    server = new HealthServer(makeFakePoller(), 0);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const unknown = await postCommand({ command: "restart" });
    expect(unknown.status).toBe(400);
    expect(await unknown.json()).toMatchObject({
      error: "Unknown command 'restart'. Supported commands: health.",
    });

    const unknownArg = await postCommand({ command: "health", force: true });
    expect(unknownArg.status).toBe(400);
    expect(await unknownArg.json()).toMatchObject({
      error: "Unknown argument 'force'. Allowed arguments: command, verbose.",
    });

    const invalidVerbose = await postCommand({ command: "health", verbose: "yes" });
    expect(invalidVerbose.status).toBe(400);
    expect(await invalidVerbose.json()).toMatchObject({
      error: "Invalid argument 'verbose': expected a boolean.",
    });
  });

  it("rejects non-POST methods on /command", async () => {
    server = new HealthServer(makeFakePoller(), 0);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    const res = await fetch(`${baseUrl}/command`);
    expect(res.status).toBe(405);
    expect(await res.json()).toMatchObject({ status: "method_not_allowed" });
  });

  it("rate limits commands per operator without affecting other operators", async () => {
    server = new HealthServer(makeFakePoller(), 0);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    for (let i = 0; i < 30; i += 1) {
      const res = await postCommand({ command: "health" });
      expect(res.status).toBe(200);
    }

    const limited = await postCommand({ command: "health" });
    expect(limited.status).toBe(429);
    expect(limited.headers.get("retry-after")).toEqual(expect.any(String));
    expect(await limited.json()).toMatchObject({ status: "rate_limited" });

    const otherOperator = await postCommand(
      { command: "health" },
      { "x-operator-id": "operator-2" },
    );
    expect(otherOperator.status).toBe(200);
  });

  it("validates webhook/command HMAC signatures before parsing payloads when commandSecret is configured", async () => {
    const secret = "bot-cmd-secret-1761";
    server = new HealthServer(makeFakePoller(), 0, secret);
    await server.start();
    baseUrl = `http://127.0.0.1:${server.boundPort}`;

    // Malformed JSON without a valid signature must fail with 401 unauthorized (not 400 JSON parse error)
    const unsignedMalformed = await postCommand("{bad-json", {
      "x-operator-id": "operator-sec",
    });
    expect(unsignedMalformed.status).toBe(401);
    expect(await unsignedMalformed.json()).toMatchObject({ status: "unauthorized" });

    // Wrong signature on malformed JSON also fails with 401
    const badSigMalformed = await postCommand("{bad-json", {
      "x-operator-id": "operator-sec",
      "x-predinex-timestamp": String(Math.floor(Date.now() / 1000)),
      "x-predinex-signature": "sha256=" + "0".repeat(64),
    });
    expect(badSigMalformed.status).toBe(401);

    // Valid signature on malformed JSON proceeds to JSON parser and fails with 400
    const badPayload = "{bad-json";
    const signedBadPayload = signCommand(badPayload, secret);
    const validSigMalformed = await postCommand(badPayload, {
      "x-operator-id": "operator-sec",
      "x-predinex-timestamp": signedBadPayload.timestamp,
      "x-predinex-signature": signedBadPayload.signature,
    });
    expect(validSigMalformed.status).toBe(400);

    // Valid signature on valid command payload succeeds
    const validPayload = JSON.stringify({ command: "health" });
    const signedValid = signCommand(validPayload, secret);
    const validRes = await postCommand(validPayload, {
      "x-operator-id": "operator-sec",
      "x-predinex-timestamp": signedValid.timestamp,
      "x-predinex-signature": signedValid.signature,
    });
    expect(validRes.status).toBe(200);
    expect(await validRes.json()).toMatchObject({ status: "ok", command: "health" });
  });
});
