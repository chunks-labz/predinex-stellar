/**
 * Market alert commands.
 *
 * A small, transport-agnostic command handler for managing per-user market
 * alerts (`add`, `list`, `remove`, `help`). It is deliberately free of any
 * chat/HTTP wiring so it can be driven from any front-end and unit-tested.
 *
 * - Duplicate alerts (same user, pool, condition and threshold) are
 *   rejected instead of being stored twice.
 * - User-supplied labels are normalised and bounded in length.
 * - Stellar RPC outages are reported as a friendly, retryable message
 *   rather than propagating an exception to the caller.
 * - Every command carries help text, available via `help` / `help <command>`.
 */

/** Maximum number of characters kept from a user-supplied alert label. */
export const MAX_ALERT_LABEL_LENGTH = 64;

export type AlertCondition = "above" | "below";

export interface MarketAlert {
  id: number;
  userId: string;
  poolId: number;
  condition: AlertCondition;
  /** Outcome-A probability threshold, in whole percent (1-99). */
  thresholdPercent: number;
  label: string;
}

/** Looks up whether a pool exists. May throw when the RPC is unavailable. */
export type PoolLookup = (poolId: number) => Promise<boolean>;

export interface AlertCommandResult {
  ok: boolean;
  message: string;
}

interface CommandSpec {
  usage: string;
  summary: string;
}

export const COMMAND_HELP: Readonly<Record<string, CommandSpec>> = {
  add: {
    usage: "add <poolId> <above|below> <percent> [label]",
    summary: `Create an alert when a pool's outcome-A odds cross a threshold. Labels are trimmed to ${MAX_ALERT_LABEL_LENGTH} characters.`,
  },
  list: {
    usage: "list",
    summary: "Show your active alerts.",
  },
  remove: {
    usage: "remove <alertId>",
    summary: "Delete one of your alerts by its id.",
  },
  help: {
    usage: "help [command]",
    summary: "Show all commands, or details for a single command.",
  },
};

/** Collapse whitespace, drop control characters and cap the length. */
export function sanitizeAlertLabel(raw: string): string {
  // eslint-disable-next-line no-control-regex
  const cleaned = raw.replace(/[\u0000-\u001f\u007f]/g, " ").replace(/\s+/g, " ").trim();
  return Array.from(cleaned).slice(0, MAX_ALERT_LABEL_LENGTH).join("").trimEnd();
}

/** True for errors that look like the Stellar RPC being unreachable or unhealthy. */
export function isRpcOutageError(err: unknown): boolean {
  const msg = String((err as { message?: unknown })?.message ?? err).toLowerCase();
  return /econnrefused|econnreset|enotfound|etimedout|timed out|timeout|fetch failed|network|socket hang up|\b50[234]\b|service unavailable|bad gateway/.test(
    msg,
  );
}

export function helpText(command?: string): string {
  if (command) {
    const spec = COMMAND_HELP[command.toLowerCase()];
    if (!spec) return `Unknown command "${sanitizeAlertLabel(command)}". Try "help".`;
    return `${spec.usage}\n${spec.summary}`;
  }
  const lines = Object.values(COMMAND_HELP).map((s) => `  ${s.usage} - ${s.summary}`);
  return `Available commands:\n${lines.join("\n")}`;
}

export class AlertCommands {
  private readonly alerts: MarketAlert[] = [];
  private nextId = 1;

  constructor(private readonly poolExists: PoolLookup) {}

  list(userId: string): MarketAlert[] {
    return this.alerts.filter((a) => a.userId === userId);
  }

  /** Run one command line (without any leading slash/prefix) for a user. */
  async execute(userId: string, input: string): Promise<AlertCommandResult> {
    const [rawCmd = "", ...args] = input.trim().split(/\s+/).filter(Boolean);
    const cmd = rawCmd.toLowerCase();

    switch (cmd) {
      case "":
      case "help":
        return { ok: true, message: helpText(args[0]) };
      case "list":
        return this.handleList(userId);
      case "remove":
        return this.handleRemove(userId, args);
      case "add":
        return this.handleAdd(userId, args);
      default:
        return {
          ok: false,
          message: `Unknown command "${sanitizeAlertLabel(rawCmd)}". Try "help".`,
        };
    }
  }

  private handleList(userId: string): AlertCommandResult {
    const mine = this.list(userId);
    if (mine.length === 0) return { ok: true, message: "You have no alerts." };
    const lines = mine.map(
      (a) =>
        `#${a.id} pool ${a.poolId} ${a.condition} ${a.thresholdPercent}%${a.label ? ` - ${a.label}` : ""}`,
    );
    return { ok: true, message: lines.join("\n") };
  }

  private handleRemove(userId: string, args: string[]): AlertCommandResult {
    const id = Number(args[0]);
    if (!Number.isInteger(id)) {
      return { ok: false, message: `Usage: ${COMMAND_HELP.remove.usage}` };
    }
    const idx = this.alerts.findIndex((a) => a.id === id && a.userId === userId);
    if (idx === -1) return { ok: false, message: `No alert #${id} found.` };
    this.alerts.splice(idx, 1);
    return { ok: true, message: `Removed alert #${id}.` };
  }

  private async handleAdd(userId: string, args: string[]): Promise<AlertCommandResult> {
    const [poolArg, condArg, pctArg, ...labelParts] = args;
    const poolId = Number(poolArg);
    const condition = condArg?.toLowerCase();
    const threshold = Number(pctArg);

    if (
      !Number.isInteger(poolId) ||
      poolId < 1 ||
      (condition !== "above" && condition !== "below") ||
      !Number.isInteger(threshold) ||
      threshold < 1 ||
      threshold > 99
    ) {
      return { ok: false, message: `Usage: ${COMMAND_HELP.add.usage}` };
    }

    // Reject duplicates before touching the network.
    const duplicate = this.alerts.find(
      (a) =>
        a.userId === userId &&
        a.poolId === poolId &&
        a.condition === condition &&
        a.thresholdPercent === threshold,
    );
    if (duplicate) {
      return {
        ok: false,
        message: `You already have this alert (#${duplicate.id}).`,
      };
    }

    try {
      if (!(await this.poolExists(poolId))) {
        return { ok: false, message: `Pool ${poolId} does not exist.` };
      }
    } catch (err) {
      if (isRpcOutageError(err)) {
        return {
          ok: false,
          message:
            "The Stellar RPC is temporarily unavailable. Nothing was saved - please try again shortly.",
        };
      }
      return { ok: false, message: "Could not verify the pool. Please try again later." };
    }

    // Re-check: a concurrent identical command may have won while we awaited the lookup.
    if (
      this.alerts.some(
        (a) =>
          a.userId === userId &&
          a.poolId === poolId &&
          a.condition === condition &&
          a.thresholdPercent === threshold,
      )
    ) {
      return { ok: false, message: "You already have this alert." };
    }

    const alert: MarketAlert = {
      id: this.nextId++,
      userId,
      poolId,
      condition,
      thresholdPercent: threshold,
      label: sanitizeAlertLabel(labelParts.join(" ")),
    };
    this.alerts.push(alert);
    return { ok: true, message: `Created alert #${alert.id}.` };
  }
}
