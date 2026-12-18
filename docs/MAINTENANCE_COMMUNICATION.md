# Maintenance Window Communication

Use this guide to communicate planned service maintenance clearly and to keep
updates consistent if a window changes. It is a communication checklist, not
an operations procedure; follow the relevant deployment, contract, or incident
runbook for technical steps.

## Before the window

1. Confirm the change owner, approver, affected systems, and rollback or
   recovery plan. Do not announce a start or end time until the change has an
   approved schedule.
2. Publish the notice in the project's established status and support
   channels. Update any status page or service banner that is in use, and
   directly notify affected integrators when the change may require action.
3. Give as much notice as practical for the scope and risk. If the planned
   change affects contract operations, transaction submission, API
   availability, or user funds, make the impact and expected interruption
   especially explicit. No fixed notice period is assumed by this guide.
4. State all times in UTC using an unambiguous date and include the expected
   duration. Describe the affected network and services separately when their
   impact differs.

## Required notice details

Include:

- planned start, expected end, and timezone (`UTC`);
- affected services, networks, and user groups;
- expected impact, including whether reads, writes, transaction submission,
  claims, or the web interface may be unavailable or delayed;
- any user action needed before or after maintenance;
- what remains operational, if known;
- how progress and completion will be communicated;
- a contact or support route, without exposing credentials or sensitive
  operational details.

Avoid promising zero downtime unless the change has been verified to support
it. Do not publish secret keys, private endpoints, or exploit-sensitive
incident details.

## During and after the window

- Post an update when work begins, when the expected duration or impact
  changes, and when service is restored.
- If work will exceed the announced end time, state the revised estimate and
  next update time; do not leave the original notice stale.
- After completion, confirm which services were checked and whether any
  follow-up action is required from users.
- If maintenance becomes an unplanned outage or impacts funds or settlement
  integrity, switch to the [production incident runbook](./INCIDENT_RUNBOOK.md)
  and communicate using the incident process.

## Copyable templates

### Planned notice

> **Scheduled maintenance — [service/network]**
>
> **Window:** [YYYY-MM-DD HH:MM–HH:MM UTC] (expected duration: [duration])
>
> **Impact:** [affected functions and expected behavior; identify read/write or
> transaction impact]
>
> **Action required:** [none / describe action]
>
> We will post an update when work begins and when service is restored. Updates:
> [status/support location]. Contact: [support route].

### Window extended

> **Maintenance update — [service/network]**
>
> Work is taking longer than planned. The current impact is [impact]. The
> revised expected completion is [YYYY-MM-DD HH:MM UTC], and the next update
> will be posted by [YYYY-MM-DD HH:MM UTC]. [Action required, if any].

### Complete

> **Maintenance complete — [service/network]**
>
> Work completed at [YYYY-MM-DD HH:MM UTC]. [Services/functions] have been
> checked and are [available / recovering]. [Any remaining impact or user
> action]. We will post further updates at [status/support location].