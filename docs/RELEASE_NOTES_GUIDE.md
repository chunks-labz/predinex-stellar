# Release Notes Template Guide

This document provides guidance on using the release notes template and ensuring consistent communication of release information.

## Overview

The [RELEASE_NOTES_TEMPLATE.md](./RELEASE_NOTES_TEMPLATE.md) is the canonical template for all Predinex Stellar releases. It ensures that release notes are:
- **Consistent** across all releases
- **Complete** with all relevant information for stakeholders
- **Clear** about deployment steps and verification procedures
- **Actionable** for operators and end users

## Usage

For each release, follow these steps:

### 1. Copy the Template

Copy everything from the `---` marker through the end of the file in `RELEASE_NOTES_TEMPLATE.md`.

### 2. Create a New Release Section

Add the copied content as a new section at the top of [`CHANGELOG.md`](../CHANGELOG.md).

### 3. Fill in Placeholders

Replace all the following:
- `vX.Y.Z` → your actual version (e.g., `v1.2.3`)
- `YYYY-MM-DD` → release date (e.g., `2026-03-25`)
- `<!-- placeholders -->` → actual changes and descriptions

### 4. Clean Up

Delete every section heading that has no entries. For example, if there are no breaking changes, delete the "⚠️ Breaking changes" section entirely.

### 5. Add GitHub Release Link

Once the release tag is published to GitHub, add the release link at the bottom:

```markdown
**GitHub release link:** https://github.com/chunks-labz/predinex-stellar/releases/tag/vX.Y.Z
```

## Template Sections

### Standard Change Categories

| Section | Emoji | Covers | Label |
|---------|-------|--------|-------|
| ⛓ Contract | ⛓ | Soroban contracts in `contracts/` | `area: contract` |
| 🌐 Web | 🌐 | Next.js frontend in `web/` | `area: web` |
| 🤖 Bot | 🤖 | Off-chain settlement bot in `bot/` | (ops) |
| 📖 Docs | 📖 | READMEs, docs, inline comments | `area: docs` |
| ⚙️ Ops & CI | ⚙️ | GitHub Actions, scripts, tooling | `area: ops` |

### Special Sections

#### ⚠️ Breaking Changes
List any breaking changes with:
- **[Component]**: Component name (e.g., Contract, Web API)
- Description of what broke
- Impact and affected users/systems
- Migration path for operators

Example:
```markdown
- **[Contract]**: The `claim_winnings` entrypoint now requires the pool to be in `settled` state.
  Previously it would claim from `liquidated` pools. Operators must ensure no pools are in a
  transition state before deploying this version. See the migration steps below.
```

#### 🔄 Migration Steps
If breaking changes or data migrations are required:
1. Step 1 description
2. Step 2 description
3. Step 3 description

#### ✅ Deployment Verification Checklist
A standardized checklist operators use after deployment to verify everything is working.

Provided checks:
- Contract deployed and IDs updated
- Admin address verification
- Pause state check
- Bot health and operation
- Web app connectivity
- Smoke tests on testnet
- API versioning

Customize for your release and add release-specific checks as needed.

#### 🔙 Rollback Checklist
Instructions for reverting a problematic release:
- Identifying the last known-good version
- Re-deploying previous contracts
- Reverting services
- Verification steps
- Incident documentation

## Release Communication

### Distribution Channels

| Channel | Owner | When | Format |
|---------|-------|------|--------|
| `CHANGELOG.md` | Merged via PR | On merge to `main` | Markdown file |
| GitHub Releases | Protocol lead / Release engineer | On tag push | GitHub release page |
| Discord `#predinex-releases` | Release engineer | After GitHub release | Formatted announcement |
| Status page | Ops on-call | Mainnet-affecting releases | Status page update |

### Announcement Template

When publishing to Discord, use this format:

```
📢 **Release vX.Y.Z** — [Release date]

[One-sentence summary of the most significant change]

🔗 Release notes: https://github.com/chunks-labz/predinex-stellar/releases/tag/vX.Y.Z

🎯 Key changes:
- [Bullet 1]
- [Bullet 2]
- [Bullet 3]

⚡ For operators: See deployment verification checklist in release notes.

Closes: #[issue numbers]
```

## Related Documents

- [RELEASE.md](../RELEASE.md) — Release checklist and version tagging guide
- [DEPLOYMENT_RUNBOOK.md](./DEPLOYMENT_RUNBOOK.md) — Build, deploy, and verify steps
- [ADMIN_RECOVERY_PROCEDURES.md](./ADMIN_RECOVERY_PROCEDURES.md) — Rollback and recovery steps
- [CONTRIBUTING.md](../CONTRIBUTING.md) — Contribution guidelines

## PR Labels and Changelog Categories

Every PR should carry one `area:` label. GitHub uses `.github/release.yml` to automatically group PRs by label.

| Label | Changelog section | Covers |
|---|---|---|
| `area: contract` | ⛓ Contract | `contracts/` — Rust source, tests, deployment scripts |
| `area: web` | 🌐 Web | `web/` — Next.js pages, components, hooks, styles |
| `area: docs` | 📖 Docs | `*.md` files, `web/docs/`, inline code comments |
| `area: ops` | ⚙️ Ops & CI | `.github/`, `scripts/`, tooling, dependency bumps |

The `bot` changes fall under `area: ops` unless a dedicated label is added. Cross-area PRs should carry the label for the primary change area. `bug` and `enhancement` can be added alongside an `area:` label.

## Best Practices

1. **Write for your audience**: Breaking changes are written for operators; new features for end users
2. **Be specific**: "Fixed pool settlement" is vague; "Fixed settlement pools remaining in `settling` state indefinitely (issue #1234)" is clear
3. **Link to issues**: Always reference the issue number for traceability
4. **Test release notes**: Ensure the deployment verification checklist is accurate for your release
5. **Review with ops**: Have someone from operations review before publishing
6. **Keep it concise**: One line per bullet point; expand only if necessary

## Examples

### Minimal Release
```markdown
## [v1.0.1] - 2026-03-25

> **Summary:** Fixed pool settlement race condition that could cause duplicate settlement attempts.

### 🐛 Bug Fixes

- Fixed settlement pools remaining in `settling` state indefinitely (#1234)
- Fixed race condition when multiple settlement transactions attempt on the same pool (#1235)

### ✅ Deployment Verification Checklist

- [ ] Contract deployed and `CONTRACT_ID` updated in environment config
- [ ] `is_paused()` returns `false`
- [ ] Settlement bot is running (`GET /health/metrics`)
- [ ] Web app connects correctly (Settings → Debug → Contract Info)
```

### Major Release with Breaking Changes
```markdown
## [v2.0.0] - 2026-03-25

> **Summary:** Upgraded settlement bot to use async settlement batching, reducing settlement latency by 90%.

### ⛓ Contract
- Introduced new `SettlePoolRequest` struct for batch settlement (#1200)
- Added `settle_pools` entrypoint for atomic multi-pool settlement

### 🤖 Bot
- Implemented async settlement batching algorithm
- Reduced settlement latency from 30s to 3s average

### ⚠️ Breaking Changes

- **[Bot]**: The bot now requires the new `settle_pools` entrypoint. Contracts built with
  older versions do not support this endpoint. Upgrade the contract before upgrading the bot.

- **[API]**: The `GET /pools/{id}/settlement-status` endpoint was removed in favor of
  event-based polling. Clients must subscribe to `PoolSettled` and `PoolSettling` events instead.

### 🔄 Migration Steps

1. Deploy new contract version (v2.0.0)
2. Wait for contract confirmation (typically 5-10 seconds)
3. Upgrade settlement bot (`docker pull predinex/bot:v2.0.0 && docker-compose up -d`)
4. Update client code to use event subscriptions instead of polling the removed endpoint
5. Run smoke tests on testnet before promoting to mainnet

### ✅ Deployment Verification Checklist

- [ ] New contract deployed and `CONTRACT_ID_V2` environment variable set
- [ ] Settlement bot is running and batching settlements (`GET /health/metrics` shows `batch_size > 1`)
- [ ] No `PoolSettling` events older than 10 seconds on mainnet
- [ ] Web app subscribed to `PoolSettled` and `PoolSettling` events (check browser console for event logs)
- [ ] Smoke test: Create market → Place bets → Verify settlement within 5 seconds
```

## Troubleshooting

### I forgot to add a change to release notes

1. If the release tag is already pushed, amend the GitHub release page directly
2. Update the `CHANGELOG.md` entry with the missed change and re-merge to `main`
3. Document the change in the incident channel

### A breaking change wasn't caught during review

1. Assess impact on operations and customers
2. Decide: rollback or proceed with mitigation
3. Document in the incident channel with links to follow-up issues
4. Add a note to the rollback checklist for future reference

### Help text in the template is unclear

Please open an issue or PR to improve this guide. Clear communication is essential for safe releases.
