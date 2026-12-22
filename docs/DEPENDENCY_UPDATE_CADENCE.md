# Dependency Update Cadence

This page defines **when** dependencies are reviewed and updated. It is the
authoritative cadence; the procedures and exact configuration live in
[CONTRIBUTING.md §9–§10](../CONTRIBUTING.md#9-automated-dependency-updates-dependabot)
and [`.github/dependabot.yml`](../.github/dependabot.yml). This is a documentation-only
addition — no workflow or configuration behavior changes here.

## Sources covered

Dependabot opens PRs **weekly** for the ecosystems below (all configured in
[`.github/dependabot.yml`](../.github/dependabot.yml)):

| Ecosystem | Directory | Grouping |
| --- | --- | --- |
| npm | `/web`, `/bot`, `/api` | patch + minor grouped as `npm-non-major` |
| Cargo | `/contracts/predinex`, `/` (workspace) | patch + minor grouped as `cargo-non-major` |

`stellar-lend` prototype contracts and `/api` (no committed lockfile) are outside
the automated audit scope; see [CONTRIBUTING.md §10](../CONTRIBUTING.md#10-dependency-vulnerability-auditing).

## Cadence

| When | Action | Owner / mechanism |
| --- | --- | --- |
| Weekly | Dependabot opens grouped patch/minor PRs; major bumps arrive as separate PRs | Dependabot (`schedule.interval: weekly`) |
| On each Dependabot PR | Run CI; auto-merge patch/minor only when all checks, including `Dependency Audit`, are green | `.github/workflows/dependabot-auto-merge.yml` |
| Weekly (Mondays) | `npm audit` (`--audit-level=high`) for `/web` and `/bot`, `cargo audit` for the contract/workspace; summarized by the `Dependency Audit` gate | `.github/workflows/security-audit.yml` |
| On PRs / pushes to `main` that touch a manifest or lockfile | Same audits run as a required check | `.github/workflows/security-audit.yml` |
| As needed (urgent) | High/critical advisory: open a manual update PR immediately; do not wait for the weekly cycle | Service owner / security owner |
| Monthly | Review open/stale Dependabot PRs, suppress noise, and confirm rotation of any credential used by automation (see [Key Custody Requirements](./KEY_CUSTODY_REQUIREMENTS.md)) | Engineering team |
| Each release | Confirm the release set has no unresolved high/critical advisory as a gate in the [Deployment Verification Checklist](./DEPLOYMENT_VERIFICATION_CHECKLIST.md) | Release owner |

## Rules

- Patch and minor updates are grouped per ecosystem to keep the review queue small;
  major bumps stay separate so breaking changes get focused review.
- Never merge a Dependabot PR with failing CI. Investigate the failure before
  re-triggering or merging; do not skip checks.
- `Dependency Audit` must be green for auto-merge — a PR introducing a high or
  critical advisory is never auto-merged.
- Security-driven updates take priority over the weekly cadence and follow the
  coordinated-disclosure timelines in [SECURITY.md](../SECURITY.md).
- After any dependency change that affects the contract, rebuild and re-run the
  WASM checksum and bytecode verification steps in the
  [Deployment Verification Checklist](./DEPLOYMENT_VERIFICATION_CHECKLIST.md).
