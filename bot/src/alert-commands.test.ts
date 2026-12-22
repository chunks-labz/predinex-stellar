import { describe, expect, it, vi } from "vitest";
import {
  AlertCommands,
  COMMAND_HELP,
  MAX_ALERT_LABEL_LENGTH,
  helpText,
  isRpcOutageError,
  sanitizeAlertLabel,
} from "./alert-commands.js";

const make = (lookup = vi.fn().mockResolvedValue(true)) => ({
  lookup,
  cmds: new AlertCommands(lookup),
});

describe("duplicate alerts", () => {
  it("rejects an identical alert from the same user", async () => {
    const { cmds } = make();
    expect((await cmds.execute("u1", "add 1 above 60")).ok).toBe(true);
    const dup = await cmds.execute("u1", "add 1 ABOVE 60 other label");
    expect(dup.ok).toBe(false);
    expect(dup.message).toContain("already have");
    expect(cmds.list("u1")).toHaveLength(1);
  });

  it("allows the same alert for another user or a different threshold", async () => {
    const { cmds } = make();
    await cmds.execute("u1", "add 1 above 60");
    expect((await cmds.execute("u2", "add 1 above 60")).ok).toBe(true);
    expect((await cmds.execute("u1", "add 1 above 70")).ok).toBe(true);
  });

  it("does not store two alerts when identical commands race", async () => {
    const { cmds } = make();
    await Promise.all([cmds.execute("u1", "add 1 below 40"), cmds.execute("u1", "add 1 below 40")]);
    expect(cmds.list("u1")).toHaveLength(1);
  });
});

describe("label bounding", () => {
  it("caps length and strips control characters", () => {
    expect(sanitizeAlertLabel("x".repeat(500))).toHaveLength(MAX_ALERT_LABEL_LENGTH);
    expect(sanitizeAlertLabel("a\u0000b\n\tc")).toBe("a b c");
  });

  it("stores a bounded label from the add command", async () => {
    const { cmds } = make();
    await cmds.execute("u1", `add 2 below 30 ${"y".repeat(300)}`);
    expect(cmds.list("u1")[0].label.length).toBeLessThanOrEqual(MAX_ALERT_LABEL_LENGTH);
  });
});

describe("RPC outages", () => {
  it("returns a friendly retryable message and stores nothing", async () => {
    const { cmds } = make(vi.fn().mockRejectedValue(new Error("fetch failed: ECONNREFUSED")));
    const res = await cmds.execute("u1", "add 1 above 60");
    expect(res.ok).toBe(false);
    expect(res.message).toContain("temporarily unavailable");
    expect(cmds.list("u1")).toHaveLength(0);
  });

  it("handles non-outage lookup failures without throwing", async () => {
    const { cmds } = make(vi.fn().mockRejectedValue(new Error("boom")));
    const res = await cmds.execute("u1", "add 1 above 60");
    expect(res.ok).toBe(false);
    expect(res.message).not.toContain("boom");
  });

  it("classifies outage errors", () => {
    expect(isRpcOutageError(new Error("503 Service Unavailable"))).toBe(true);
    expect(isRpcOutageError(new Error("request timed out"))).toBe(true);
    expect(isRpcOutageError(new Error("invalid argument"))).toBe(false);
  });

  it("reports a missing pool", async () => {
    const { cmds } = make(vi.fn().mockResolvedValue(false));
    expect((await cmds.execute("u1", "add 9 above 60")).message).toContain("does not exist");
  });
});

describe("help text", () => {
  it("documents every command", () => {
    const all = helpText();
    for (const [name, spec] of Object.entries(COMMAND_HELP)) {
      expect(spec.usage.length).toBeGreaterThan(0);
      expect(spec.summary.length).toBeGreaterThan(0);
      expect(all).toContain(spec.usage);
      expect(helpText(name)).toContain(spec.summary);
    }
  });

  it("is reachable via execute", async () => {
    const { cmds } = make();
    expect((await cmds.execute("u1", "help")).message).toContain("Available commands");
    expect((await cmds.execute("u1", "help add")).message).toContain("add <poolId>");
    expect((await cmds.execute("u1", "")).ok).toBe(true);
    expect((await cmds.execute("u1", "nope")).ok).toBe(false);
  });
});

describe("list and remove", () => {
  it("lists and removes only the caller's alerts", async () => {
    const { cmds } = make();
    await cmds.execute("u1", "add 1 above 60 mine");
    expect((await cmds.execute("u1", "list")).message).toContain("mine");
    expect((await cmds.execute("u2", "remove 1")).ok).toBe(false);
    expect((await cmds.execute("u1", "remove 1")).ok).toBe(true);
    expect((await cmds.execute("u1", "list")).message).toBe("You have no alerts.");
  });
});
