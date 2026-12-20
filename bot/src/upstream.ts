import { recordUpstreamTimeout } from "./upstream-metrics.js";

export const RPC_TIMEOUT_ERROR_CODE = "RPC_TIMEOUT" as const;

/** A timeout is safe for callers to retry because no response was received. */
export class UpstreamTimeoutError extends Error {
  readonly retryable = true;
  readonly code: "UPSTREAM_TIMEOUT" | typeof RPC_TIMEOUT_ERROR_CODE = "UPSTREAM_TIMEOUT";

  constructor(
    public readonly upstream: string,
    public readonly timeoutMs: number,
    message = `${upstream} request timed out after ${timeoutMs}ms`,
  ) {
    super(message);
    this.name = "UpstreamTimeoutError";
  }
}

export class RpcTimeoutError extends UpstreamTimeoutError {
  override readonly code = RPC_TIMEOUT_ERROR_CODE;

  constructor(
    public readonly operation: string,
    timeoutMs: number,
  ) {
    super(
      "soroban-rpc",
      timeoutMs,
      `Stellar RPC call "${operation}" timed out after ${timeoutMs}ms`,
    );
    this.name = "RpcTimeoutError";
  }
}

export async function withUpstreamTimeout<T>(
  operation: Promise<T>,
  upstream: string,
  timeoutMs: number,
): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      operation,
      new Promise<T>((_, reject) => {
        timer = setTimeout(() => {
          recordUpstreamTimeout(upstream);
          reject(new UpstreamTimeoutError(upstream, timeoutMs));
        }, timeoutMs);
      }),
    ]);
  } finally {
    if (timer) clearTimeout(timer);
  }
}

export async function withRpcTimeout<T>(
  operationPromise: Promise<T>,
  operationName: string,
  timeoutMs: number,
): Promise<T> {
  if (!Number.isFinite(timeoutMs) || timeoutMs <= 0) {
    return operationPromise;
  }
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      operationPromise,
      new Promise<T>((_, reject) => {
        timer = setTimeout(() => {
          recordUpstreamTimeout("soroban-rpc");
          reject(new RpcTimeoutError(operationName, timeoutMs));
        }, timeoutMs);
      }),
    ]);
  } finally {
    if (timer) clearTimeout(timer);
  }
}
