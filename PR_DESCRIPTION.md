## Summary

Adds a small, transport-agnostic market alert command handler to the bot (`bot/src/alert-commands.ts`) covering four issues:

- **Deduplicate market alert commands** – an alert with the same user, pool, condition and threshold is rejected instead of stored twice (re-checked after the async pool lookup, so racing identical commands can't both succeed).
- **Bound user-supplied labels** – labels are whitespace-normalised, stripped of control characters and capped at 64 characters.
- **Handle Stellar RPC outages gracefully** – a failing pool lookup returns a "temporarily unavailable, nothing was saved" message instead of throwing; nothing is stored.
- **Help text for every command** – `help` lists all commands; `help <command>` shows usage and summary.

Docs: short section added to `bot/DEPLOYMENT.md`.

## Testing

- New `bot/src/alert-commands.test.ts` (dedupe, race, label cap, outage, help coverage for every command, list/remove).
- `npx vitest run` in `bot/`: all new tests pass.
- Pre-existing, unrelated failures on `main` (not touched): `tsc --noEmit` error `withWorkerSpan` in `src/executor.ts`, and one `executor.test.ts` dry-run test.

## Notes

No existing public interfaces changed; this is a new module only.

Closes chunks-labz/predinex-stellar#1801
Closes chunks-labz/predinex-stellar#1802
Closes chunks-labz/predinex-stellar#1803
Closes chunks-labz/predinex-stellar#1804
