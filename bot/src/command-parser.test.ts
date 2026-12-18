import { describe, expect, it, vi } from "vitest";
import { AlertCommands, COMMAND_HELP } from "./alert-commands.js";

describe("alert command argument parsing", () => {
  it("trims whitespace and normalizes command and condition casing", async () => {
    const lookup = vi.fn().mockResolvedValue(true);
    const cmds = new AlertCommands(lookup);

    const result = await cmds.execute("u1", "  ADD   7   BELOW   25   my   alert   ");

    expect(result.ok).toBe(true);
    expect(lookup).toHaveBeenCalledWith(7);
    expect(cmds.list("u1")[0]).toMatchObject({
      poolId: 7,
      condition: "below",
      thresholdPercent: 25,
      label: "my alert",
    });
  });

  it.each([
    "add",
    "add 1",
    "add 1 above",
    "add abc above 50",
    "add 0 above 50",
    "add -3 above 50",
    "add 1.5 above 50",
    "add 1 sideways 50",
    "add 1 above 0",
    "add 1 above 100",
    "add 1 above 50.5",
    "add 1 above NaN",
  ])("rejects malformed add command %j without looking up the pool", async (input) => {
    const lookup = vi.fn().mockResolvedValue(true);
    const cmds = new AlertCommands(lookup);

    const result = await cmds.execute("u1", input);

    expect(result).toEqual({ ok: false, message: `Usage: ${COMMAND_HELP.add.usage}` });
    expect(lookup).not.toHaveBeenCalled();
    expect(cmds.list("u1")).toHaveLength(0);
  });

  it.each(["remove", "remove abc", "remove 1.5"])(
    "rejects malformed remove command %j with usage",
    async (input) => {
      const cmds = new AlertCommands(vi.fn().mockResolvedValue(true));

      expect((await cmds.execute("u1", input)).message).toBe(
        `Usage: ${COMMAND_HELP.remove.usage}`,
      );
    },
  );

  it("handles uppercase list and reports missing remove targets", async () => {
    const cmds = new AlertCommands(vi.fn().mockResolvedValue(true));

    expect(await cmds.execute("u1", "  LIST  ")).toEqual({
      ok: true,
      message: "You have no alerts.",
    });
    expect(await cmds.execute("u1", "remove 99")).toEqual({
      ok: false,
      message: "No alert #99 found.",
    });
  });

  it("sanitizes labels supplied through the command parser", async () => {
    const cmds = new AlertCommands(vi.fn().mockResolvedValue(true));

    await cmds.execute("u1", "add 2 above 60 line\u0000one\n\tline two");

    expect(cmds.list("u1")[0].label).toBe("line one line two");
  });

  it("sanitizes unknown command names in error responses", async () => {
    const cmds = new AlertCommands(vi.fn().mockResolvedValue(true));

    const result = await cmds.execute("u1", "bogus\u0000command");

    expect(result.ok).toBe(false);
    expect(result.message).toBe('Unknown command "bogus command". Try "help".');
  });
});
