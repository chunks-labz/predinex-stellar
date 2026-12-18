# Contributing to Predinex Stellar

Welcome, and thank you for your interest in contributing! This guide covers everything you need to go from a clean checkout to an open pull request: local setup, running checks, documentation standards, and the issue workflow.

---

## Table of Contents

1. [Prerequisites](#1-prerequisites)
2. [Local Setup](#2-local-setup)
3. [Running Web Checks](#3-running-web-checks)
4. [Running Contract Checks](#4-running-contract-checks)
5. [Documentation Standards](#5-documentation-standards)
6. [Issue and PR Workflow](#6-issue-and-pr-workflow)
7. [Error Code Stability Policy](#7-error-code-stability-policy)
8. [CI Expectations](#8-ci-expectations)
9. [Automated Dependency Updates (Dependabot)](#9-automated-dependency-updates-dependabot)
10. [Dependency Vulnerability Auditing](#10-dependency-vulnerability-auditing)
11. [API Schema Snapshots](#11-api-schema-snapshots)

---

## 1. Prerequisites

| Tool | Minimum version | Notes |
|------|----------------|-------|
| Node.js | 18 | 22 is used in CI |
| npm | 8 | **Do not use pnpm or yarn** — it creates lockfile conflicts |
| Rust + Cargo | stable (1.74+) | Install via [rustup.rs](https://rustup.rs) |
| `wasm32-unknown-unknown` | — | `rustup target add wasm32-unknown-unknown` |
| Stellar CLI | 21+ | [Installation guide](https://developers.stellar.org/docs/build/smart-contracts/getting-started/setup) |
| Freighter wallet | latest | [freighter.app](https://www.freighter.app) — browser extension for UI testing |

Run the bootstrap script to verify everything is installed:

```bash
./scripts/bootstrap.sh
```

---

## 2. Local Setup

### Clone and install

```bash
git clone <repository-url>
cd predinex-stellar

# Install web dependencies
cd web
npm install
cd ..
```

### Environment variables

Create `web/.env.local` with:

```env
NEXT_PUBLIC_APP_URL=http://localhost:3000
NEXT_PUBLIC_NETWORK=testnet
NEXT_PUBLIC_SOROBAN_CONTRACT_ID=<testnet-contract-C-strkey>
```

The contract address for the shared testnet deployment is in `web/.env.example`. For a local deployment, follow the [Local End-to-End Runbook](./docs/local-runbook.md).

### Start the development server

```bash
cd web
npm run dev
```

Open [http://localhost:3000](http://localhost:3000).

---

## 3. Running Web Checks

All three checks must pass before opening a PR. Run them from the `web/` directory:

```bash
# Lint
npm run lint

# Auto-fix linting issues
npm run lint:fix

# Unit tests (single run, matches CI)
npm test -- --run

# Production build
npm run build
```

### Test suite

Tests live in `web/tests/` and use [Vitest](https://vitest.dev/) with React Testing Library.

| Directory | What it covers |
|-----------|---------------|
| `tests/components/` | React component behaviour |
| `tests/routes/` | Route-level smoke tests — verifies every top-level App Router page mounts without crashing |
| `tests/lib/` | API client and utility functions |
| `tests/helpers/` | Shared render helpers (`renderWithProviders`) |
| `tests/integration/` | Cross-cutting integration scenarios |

Run a single file during development:

```bash
npm test -- --run tests/routes/smoke.test.tsx
```

Run in watch mode while iterating:

```bash
npm test -- --watch
```

Run with coverage:

```bash
npm run test:coverage
```

**When adding a new top-level route**, add a smoke test entry to `tests/routes/smoke.test.tsx` so CI catches broken imports or missing providers at the route level.

---

## 4. Running Contract Checks

Run these from `contracts/predinex/`:

```bash
# Format check
cargo fmt --check

# Auto-fix formatting
cargo fmt

# Lint
cargo clippy -- -D warnings

# Auto-fix clippy suggestions where possible
cargo clippy --fix --allow-dirty

# Unit tests
cargo test
```

To build the WASM artifact:

```bash
stellar contract build
```

The compiled output lands at `contracts/predinex/target/wasm32v1-none/release/predinex.wasm`.

### Troubleshooting Local Test Failures

If tests fail locally but pass in CI, consult the [Contract Test Determinism Guide](./docs/CONTRACT_TEST_DETERMINISM.md). Common causes include:

- **Rust version mismatch:** The workspace uses a pinned toolchain (1.87.0) via `rust-toolchain.toml`. Verify with `rustc --version`.
- **Wrong WASM target:** Use `wasm32v1-none`, not `wasm32-unknown-unknown`. Add it with `rustup target add wasm32v1-none`.
- **Stale build cache:** Clear with `cargo clean` before retrying.

For a full local deploy-to-testnet walkthrough, see the [Local End-to-End Runbook](./docs/local-runbook.md).

---

## 5. Documentation Standards

### Code comments

Only add a comment when the **why** is non-obvious — a hidden constraint, a subtle invariant, or a workaround for a specific bug. Do not comment on what the code does; well-named identifiers already do that.

### JSDoc

Add JSDoc to exported utility functions and complex hooks. One short summary line is enough; avoid multi-paragraph blocks.

### Architecture docs

Significant architectural decisions (new caching strategies, contract interface changes, new hooks) belong in `web/docs/`. Reference them from `web/DEVELOPMENT.md` or `web/FRONTEND.md` as appropriate.

### Contract interface changes

Any change that touches the contract state or upgrade flow must follow the process in [docs/CONTRACT_UPGRADE_PROCEDURE.md](./docs/CONTRACT_UPGRADE_PROCEDURE.md). Breaking changes require an explicit version bump, a migration plan, and testnet verification before the PR can be merged.

---

## 6. Issue and PR Workflow

### Stellar Wave Program

This repository participates in the **Stellar Wave** program, a community-driven initiative to accelerate protocol development. Issues eligible for the Wave program are labeled with an `area:` tag indicating the impacted subsystem (`area: contract`, `area: web`, `area: docs`, or `area: ops`).

For full details on the Wave program, area taxonomy, acceptance criteria, and triage process, see [`.github/PROGRAM.md`](./.github/PROGRAM.md).

### Picking up an issue

1. Comment on the issue to let others know you are working on it.
2. Check application limits if the issue is part of the Wave program.
3. Fork the repository and clone your fork.
4. Create a branch from `main` using the convention below.

### Branch naming

```
<type>/<short-description>
```

Examples:

- `feat/route-smoke-tests`
- `fix/market-pagination-reset`
- `docs/contributing-guide`
- `refactor/wallet-adapter-cleanup`

### Commit messages

Write imperative-mood subject lines under 72 characters. Put context in the body when needed.

```
feat: add smoke tests for all top-level App Router routes

Covers home, markets, create, dashboard, disputes, rewards,
activity, and incentives. Uses a shared provider harness so
route-level provider failures are caught independently of the
component suite.
```

### Pull request checklist

Before marking a PR ready for review:

- [ ] Code is formatted and linted (`npm run lint:fix`, `cargo fmt`)
- [ ] `npm run lint` passes
- [ ] `npm test -- --run` passes (no new failures)
- [ ] `npm run build` succeeds
- [ ] Contract checks pass if contract files were touched (`cargo fmt --check`, `cargo clippy`, `cargo test`)
- [ ] PR description references the issue number(s) with `Closes #<number>`
- [ ] New top-level routes include a smoke test entry in `tests/routes/smoke.test.tsx`
- [ ] New architectural decisions are documented in `web/docs/`

### PR description template

The repository provides a pull request template at `.github/PULL_REQUEST_TEMPLATE.md`. Fill it in completely — incomplete descriptions slow down review.

---

## 7. Error Code Stability Policy

The `ContractError` enum in `contracts/predinex/src/lib.rs` assigns explicit integer discriminants to every variant. These error codes are part of the contract's public API and are matched on by SDK consumers, cross-language indexers, bots, and off-chain monitoring tools.

### Rules

1. **Never reassign a published discriminant.** Once an error code has been included in a release, that numeric value is permanently reserved — even if the corresponding variant is removed.
2. **Mark removed variants as reserved.** Replace a deleted variant with an underscored placeholder (e.g., `_Reserved13 = 13`) and annotate it with a `// (reserved — removed variant)` comment. This makes the gap self-documenting and prevents accidental reuse.
3. **Always assign new variants the next available integer.** Do not insert variants mid-sequence; append them at the end of the enum.
4. **The enum is `#[non_exhaustive]`.** Downstream consumers must always handle unknown error codes via a catch-all arm (`_ => ...`). This gives us forward-compatibility headroom without breaking matches at compile time.

### Why this matters

Stellar contract error codes propagate as `u32` values in the transaction result. If we reused a previously published discriminant, an indexer or bot that matches on that numeric value could silently misinterpret a new error as an old, unrelated one — leading to incorrect off-chain state or missed recovery logic.

---

## 8. CI Expectations

The CI workflow (`.github/workflows/ci.yml`) runs on every push and pull request to `main`. It includes:

| Job | Steps |
|-----|-------|
| **Lint & Format Gate** | Runs on every PR; checks `cargo fmt --all --check` (fails with diff), `cargo clippy --workspace -- -D warnings`, and `npm run lint`. Use auto-fix commands (`cargo fmt`, `npm run lint:fix`) to resolve violations. |
| **Web Checks** | `npm ci` → `npm run lint` → `npm test -- --run` → `npm run build` |
| **Bundle size budget** | Checked on PRs; fails if JS exceeds 350 KB, CSS exceeds 80 KB, or total static exceeds 500 KB |
| **Contract Checks** | `cargo fmt --check` → `cargo clippy -- -D warnings` → `cargo test` |
| **Migration Rollback Gate** | Applies and rolls back each `db/migrations` pair against an empty Postgres and fails on missing, empty or irreversible rollbacks. See [docs/MIGRATIONS.md](./docs/MIGRATIONS.md) to run it locally. |
| **Dependency Audit** | `npm audit` and `cargo audit`; runs on PRs that touch a manifest or lockfile, and weekly. See [§10](#10-dependency-vulnerability-auditing) |

Run all of these locally before pushing to avoid CI failures blocking your PR.

---

For deeper context on the project architecture, see:

- [Frontend Development Guide](./web/DEVELOPMENT.md)
- [Frontend Architecture](./web/FRONTEND.md)
- [Local End-to-End Runbook](./docs/local-runbook.md)
- [Release Process](./RELEASE.md)

---

## 9. Automated Dependency Updates (Dependabot)

See the [Dependency Update Cadence](./docs/DEPENDENCY_UPDATE_CADENCE.md) for a summary of when dependencies are reviewed and updated. Dependabot is configured in [`.github/dependabot.yml`](./.github/dependabot.yml) and opens pull requests weekly for both package ecosystems:

| Ecosystem | Directory | Label |
|-----------|-----------|-------|
| npm | `/web` | `dependencies`, `npm` |
| npm | `/bot` | `dependencies`, `npm` |
| npm | `/api` | `dependencies`, `npm` |
| Cargo | `/contracts/predinex` | `dependencies`, `cargo` |
| Cargo | `/` (workspace root) | `dependencies`, `cargo` |

### Merge policy

The auto-merge workflow in [`.github/workflows/dependabot-auto-merge.yml`](./.github/workflows/dependabot-auto-merge.yml) handles PRs as follows:

| Update type | Action |
|-------------|--------|
| **Patch** (`x.y.Z`) | Auto-approved and auto-merged once CI passes — no human action needed |
| **Minor** (`x.Y.z`) | Auto-merged once CI passes — review is optional |
| **Major** (`X.y.z`) | PR opened but **not** auto-merged; requires human review and approval |

Patch and minor updates are grouped into a single weekly PR per ecosystem so the review queue stays manageable. Major version bumps always arrive as separate PRs to make breaking-change review straightforward.

Auto-merge additionally requires the **Dependency Audit** check to be green, so a Dependabot PR that pulls in a release with a known high or critical advisory is never auto-merged. See [§10](#10-dependency-vulnerability-auditing) below.

If a Dependabot PR sits in CI failure, investigate the failure before merging — do not re-trigger or skip checks.

---

## 10. Dependency Vulnerability Auditing

The workflow in [`.github/workflows/security-audit.yml`](./.github/workflows/security-audit.yml) audits every dependency set the repository ships:

| Job | Scope | Tool |
|-----|-------|------|
| `npm dependency audit` | `/web` | `npm audit --audit-level=high` |
| `Bot npm dependency audit` | `/bot` | `npm audit --audit-level=high` |
| `Cargo dependency audit` | `/contracts/predinex` (and the workspace `Cargo.lock`) | `cargo audit` |
| `Dependency Audit` | Summary gate over the three jobs above | — |

The audits run on every pull request that touches a manifest or lockfile, on pushes to `main` that do the same, weekly on Mondays, and on demand. `Dependency Audit` is the single status check to require in branch protection: it fails if any individual audit fails, is skipped, or is cancelled, so a missing audit can never be mistaken for a clean one.

`/api` is **not** covered: it has no committed lockfile, and `npm audit` cannot resolve a dependency tree without one. The `stellar-lend` prototype contracts are not covered either — they sit outside the Cargo workspace and resolve their own dependency graphs. Bringing either into scope means committing a lockfile first.

## 11. API Schema Snapshots

The public API contract is committed at [`api/schema/openapi.json`](./api/schema/openapi.json). CI regenerates it and fails when the snapshot drifts, protecting consumers from accidental breaking changes.

When an API change is intentional, run this one command from `api/`, review the JSON diff, and commit it with the code change:

```bash
npm run schema:update
```

Use `npm run schema:check` to verify the snapshot without changing files.

## ADR workflow

We use Architecture Decision Records (ADRs) to document significant design decisions. See [`docs/adr/`](docs/adr/) for existing ADRs and the [template](docs/adr/0000-adr-template.md).

When proposing a significant architectural change:
1. Check existing ADRs to avoid duplication.
2. Create a new ADR in `docs/adr/` using the template (numbered sequentially).
3. Start with status `Proposed` and open a PR for discussion.
4. After consensus, update the status to `Accepted` and merge.

ADR contents should include context, the decision made, and clear consequences (positive and negative).
