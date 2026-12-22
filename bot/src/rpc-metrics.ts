import { performance } from "node:perf_hooks";

const LATENCY_BUCKETS_SECONDS = [0.05, 0.1, 0.25, 0.5, 1, 2, 5, 10] as const;

type RpcOutcome = "success" | "error";
type RpcRetryOutcome = "allowed" | "budget_exhausted";
type RpcOperation =
  | "getAccount"
  | "simulateTransaction"
  | "sendTransaction"
  | "getTransaction"
  | "getHealth";

interface OperationMetrics {
  requests: Record<RpcOutcome, number>;
  retries: Record<RpcRetryOutcome, number>;
  durationBuckets: number[];
  durationCount: number;
  durationSum: number;
}

const operations = new Map<RpcOperation, OperationMetrics>();

function getOperationMetrics(operation: RpcOperation): OperationMetrics {
  let metrics = operations.get(operation);
  if (!metrics) {
    metrics = {
      requests: { success: 0, error: 0 },
      retries: { allowed: 0, budget_exhausted: 0 },
      durationBuckets: LATENCY_BUCKETS_SECONDS.map(() => 0),
      durationCount: 0,
      durationSum: 0,
    };
    operations.set(operation, metrics);
  }
  return metrics;
}

/** Record an RPC retry attempt or retry-budget exhaustion (#1763). */
export function recordRpcRetry(
  operation: RpcOperation,
  outcome: RpcRetryOutcome,
): void {
  const metrics = getOperationMetrics(operation);
  metrics.retries[outcome]++;
}

function recordRpcRequest(
  operation: RpcOperation,
  outcome: RpcOutcome,
  durationSeconds: number,
): void {
  const metrics = getOperationMetrics(operation);
  metrics.requests[outcome]++;
  metrics.durationCount++;
  metrics.durationSum += durationSeconds;
  LATENCY_BUCKETS_SECONDS.forEach((bucket, index) => {
    if (durationSeconds <= bucket) metrics.durationBuckets[index]++;
  });
}

/** Measure one RPC attempt, including failures, using bounded operation labels. */
export async function observeRpcCall<T>(
  operation: RpcOperation,
  call: () => Promise<T>,
): Promise<T> {
  const startedAt = performance.now();
  try {
    const result = await call();
    recordRpcRequest(operation, "success", (performance.now() - startedAt) / 1000);
    return result;
  } catch (error) {
    recordRpcRequest(operation, "error", (performance.now() - startedAt) / 1000);
    throw error;
  }
}

/** Render the bot's RPC metrics in Prometheus text exposition format. */
export function renderRpcMetrics(): string {
  const lines = [
    "# HELP predinex_rpc_requests_total Soroban RPC requests by operation and outcome.",
    "# TYPE predinex_rpc_requests_total counter",
  ];

  for (const [operation, metrics] of [...operations].sort(([a], [b]) => a.localeCompare(b))) {
    for (const outcome of ["success", "error"] as const) {
      lines.push(
        `predinex_rpc_requests_total{operation="${operation}",outcome="${outcome}"} ${metrics.requests[outcome]}`,
      );
    }
  }

  lines.push(
    "# HELP predinex_rpc_request_duration_seconds Duration of individual Soroban RPC requests.",
    "# TYPE predinex_rpc_request_duration_seconds histogram",
  );

  for (const [operation, metrics] of [...operations].sort(([a], [b]) => a.localeCompare(b))) {
    LATENCY_BUCKETS_SECONDS.forEach((bucket, index) => {
      lines.push(
        `predinex_rpc_request_duration_seconds_bucket{operation="${operation}",le="${bucket}"} ${metrics.durationBuckets[index]}`,
      );
    });
    lines.push(
      `predinex_rpc_request_duration_seconds_bucket{operation="${operation}",le="+Inf"} ${metrics.durationCount}`,
      `predinex_rpc_request_duration_seconds_sum{operation="${operation}"} ${metrics.durationSum}`,
      `predinex_rpc_request_duration_seconds_count{operation="${operation}"} ${metrics.durationCount}`,
    );
  }

  lines.push(
    "# HELP predinex_rpc_retries_total Soroban RPC retry attempts and retry budget rejections.",
    "# TYPE predinex_rpc_retries_total counter",
  );
  for (const [operation, metrics] of [...operations].sort(([a], [b]) => a.localeCompare(b))) {
    for (const outcome of ["allowed", "budget_exhausted"] as const) {
      lines.push(
        `predinex_rpc_retries_total{operation="${operation}",outcome="${outcome}"} ${metrics.retries[outcome]}`,
      );
    }
  }

  return `${lines.join("\n")}\n`;
}

/** Reset in-memory measurements; intended for isolated tests. */
export function resetRpcMetrics(): void {
  operations.clear();
}