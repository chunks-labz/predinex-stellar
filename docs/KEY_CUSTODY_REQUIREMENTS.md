# Key Custody Requirements

These are the minimum custody requirements for every key that can move funds,
settle markets, pause the contract, or deploy code in Predinex. They apply to
mainnet first and to testnet wherever a mainnet key or credential is reused.
For the operational steps (rotation commands, storage locations, recovery
transactions), see [Part 5 of the Deployment Runbook](./DEPLOYMENT_RUNBOOK.md#part-5-key-management-procedures)
and the [Oracle Rotation Procedure](./ORACLE_ROTATION.md). For how to report a
suspected key compromise, see [SECURITY.md](../SECURITY.md).

## Scope of custody

The following credentials are "keys" under this policy:

| Key / credential | Authority | Classification |
| --- | --- | --- |
| Master admin (hardware wallet) | Root recovery; can replace admin and role holders | Offline root |
| Mainnet admin / settlement signer (`get_admin`) | `settle_pool` on any pool, `set_paused`, fee setters | Production signing |
| Treasury recipient (`get_treasury_recipient`) | Withdrawals and `propose_admin` | Production signing |
| Freeze admin (`get_freeze_admin`) | `freeze_pool` / `unfreeze_pool` | Production signing |
| Deploy key (CI/CD) | Deploy contract and web artifacts only | Automation |
| Oracle provider credential (`ORACLE_SECRET`) | Off-chain outcome fetch | Automation |
| Testnet admin | Testnet deployment and settlement only | Non-production |

## Mandatory requirements

1. **Hardware-backed root.** The master admin key MUST live on a hardware wallet
   or HSM and never on a networked machine. Its seed phrase MUST be stored offline
   in a sealed, access-logged location, with at least two senior team members
   required to open it.
2. **Separation of duties.** No single person may hold a quorum of mainnet
   multi-sig signers, or both the admin and treasury recipient signers. Mainnet
   admin authority uses a 2-of-3 multi-sig; signers are held by different people
   in different physical locations.
3. **Least privilege.** The CI/CD deploy key MUST be scoped to deploy actions
   only; it MUST NOT be an admin, treasury, or freeze signer. Testnet keys MUST
   NOT be valid on mainnet. Bot credentials MUST be limited to the automation
   they perform (`AUTO_SETTLE_ENABLED`, `DRY_RUN` guardrails per the rotation
   procedure).
4. **Encrypted storage and access control.** Production keys at rest MUST be
   encrypted in an access-controlled secrets manager (for example AWS KMS or
   GitHub Secrets). Any offline paper backup MUST be stored in a separate safe
   from the device it recovers. Passwords/ reconstitution material MUST be
   shared over a separate channel from the encrypted key.
5. **No secrets in plain text.** Secret keys and seed phrases MUST NOT be placed
   in source control, chat, tickets, logs, or incident channels. Record only
   *that* a key was used or rotated, never the value. The secrets scanner
   (`.github/workflows/secrets-scan.yml`) and `.gitleaks.toml` enforce this in CI.
6. **Offline generation.** New production keypairs MUST be generated offline or
   in an HSM and MUST NOT be written to the bot host's disk in plain text. A new
   settlement signer MUST be funded before an admin transfer is proposed.
7. **Two-step admin transfer.** Admin rotation MUST use
   `propose_admin` → `accept_admin`. `set_admin` takes effect immediately without
   confirmation from the new key and is prohibited. Confirm `get_pending_admin`
   is `None` and that no stale pending address can accept before starting.
8. **Rotation cadence.** Keys MUST be rotated on or before the intervals in
   [Part 5 of the Deployment Runbook](./DEPLOYMENT_RUNBOOK.md#key-rotation-schedule):
   deploy key 30 days, freeze admin 90 days, mainnet multi-sig signers 180 days.
   Rotate immediately on suspected exposure, personnel change, or after an
   incident that used the key. The treasury key is kept offline with an audit
   trail and is not routinely rotated.
9. **Rehearsal.** Mainnet rotations MUST be rehearsed on testnet within the
   previous 30 days against the same contract version, and performed in a quiet
   settlement window with automatic settlement stopped.
10. **Accountability.** Every key has a named owner and a documented backup
    holder. Use of a production key (including each multi-sig signature) MUST be
    recorded in the change/incident ticket with timestamp, operator, and purpose.

## Confirmation checklist

Before granting or rotating a production key, confirm:

- [ ] Owner and backup holder are named and are different people.
- [ ] Key is hardware-backed or encrypted in the approved secrets manager; no plain-text copy exists.
- [ ] Scope is least-privilege and network-correct (testnet keys cannot sign mainnet transactions).
- [ ] Rotation date and next due date are recorded; rehearsal is current.
- [ ] For settlement signer changes: `get_pending_admin` is `None` and the treasury signer is available.
- [ ] For delegated settlers: creators have re-run `assign_settler`; remember there is no `revoke_settler`.

## Loss or compromise

Treat a lost or exposed production key as a SEV-1. Follow
[Incident Runbook §9](./INCIDENT_RUNBOOK.md#9-suspected-key-compromise-or-exploit):
preserve evidence, contain with the minimum reversible action (pause automatic
settlement, then the contract if required), rotate with the
[Oracle Rotation Procedure](./ORACLE_ROTATION.md), verify the
[Deployment Verification Checklist](./DEPLOYMENT_VERIFICATION_CHECKLIST.md),
and do not reuse a key that may have been exposed.
