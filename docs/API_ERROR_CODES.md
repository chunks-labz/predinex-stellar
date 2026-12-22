# HTTP API Error Code Reference

This page documents error codes returned by the Predinex HTTP API (`api/`). It
does not describe Soroban `ContractError` values; see the
[contract API reference](./API_REFERENCE.md#core-data-types) for those numeric
codes. Error codes are machine-readable identifiers; clients should branch on
`error.code`, not on human-readable messages.

## Response shape

Most API failures use this envelope. Optional fields such as `details`,
`correlationId`, and `retryAfter` depend on the route and error:

```json
{
  "success": false,
  "error": {
    "code": "VALIDATION_ERROR",
    "message": "Invalid market query parameters",
    "details": ["limit must be a positive integer"]
  },
  "timestamp": "2026-01-01T00:00:00.000Z"
}
```

The OpenAPI document at `/api/openapi.json` is the endpoint-level reference.
Some older or specialized routes use a simpler body shape, so always check the
endpoint documentation before assuming every optional field is present.

## Shared HTTP errors

| HTTP status | Code | Meaning / client action |
|---|---|---|
| 400 | `UNSUPPORTED_API_VERSION` | Requested API version is not supported. Use `v1`; see the [versioning policy](./API_REFERENCE.md#http-api-versioning-policy). |
| 400 | `VALIDATION_ERROR` | One or more request fields or query parameters are invalid. Correct the request; `details` may identify invalid fields. |
| 401 | `UNAUTHORIZED` | Authentication is missing or does not satisfy the endpoint's role or user identity requirement. Supply an appropriately configured `x-api-key`. |
| 403 | `FORBIDDEN` | The caller is authenticated but lacks permission for this operation. Do not retry without the required role. |
| 404 | `NOT_FOUND` | The route or requested resource does not exist. Confirm the URL and resource ID. |
| 409 | `NOT_CANCELLED` | A market operation requiring a cancelled market was requested for a market that is not cancelled. Refresh the market state before retrying. |
| 429 | `RATE_LIMITED` | The request limit was exceeded. Wait for the `Retry-After` interval before retrying. |
| 500 | `INTERNAL_ERROR` | An unexpected server failure occurred. Retry cautiously; include the correlation ID in a support report. |
| 501 | `NOT_IMPLEMENTED` | The requested capability is not configured or supported by the current source. Retrying unchanged will not resolve it. |
| 503 | `TRADE_HISTORY_UNAVAILABLE` | Trade history is not available from a configured source. Retry after service recovery; do not treat this as an empty export. |
| 504 | `RPC_TIMEOUT` | Upstream Stellar / Soroban RPC or indexer probe timed out before responding. Retry with bounded backoff. |

`UNSUPPORTED_API_VERSION` is returned before the route handler. `NOT_FOUND`
and `INTERNAL_ERROR` include a `correlationId` in the shared terminal
handlers; the response also carries `X-Correlation-ID` where configured.

## Request-key errors

Market creation accepts an optional `Idempotency-Key`. These errors apply when
that middleware is enabled for the endpoint:

| HTTP status | Code | Meaning / client action |
|---|---|---|
| 400 | `IDEMPOTENCY_KEY_INVALID` | The key exceeds the accepted length. Send a shorter key. |
| 409 | `IDEMPOTENCY_KEY_CONFLICT` | The key was already used with a different payload. Use a new key for a distinct request; reuse the original key and payload to replay the prior response. |
| 409 | `IDEMPOTENCY_REQUEST_IN_PROGRESS` | An identical request is still running. Wait and retry with the same key and payload. |

## Route-specific codes

These codes are emitted by specialized API modules. Their HTTP status and
response details are endpoint-specific; consult `/api/openapi.json` and the
linked endpoint documentation before implementing status-based handling.

| Code | Area | Meaning |
|---|---|---|
| `INVALID_PARAMETERS` | Insurance | Required quote, purchase, or claim parameters are absent or invalid. |
| `INVALID_ADDRESS` | Insurance, compliance, reputation | A supplied Stellar address is invalid. |
| `INVALID_POOL_ID` | Insurance | The pool ID is not an integer. |
| `MISSING_ADDRESS` | Reputation | A user address is required. |
| `INVALID_REQUEST` | Compliance, reputation | Required request fields are absent. |
| `QUOTE_FAILED` | Insurance | Quote calculation failed. |
| `PURCHASE_FAILED` | Insurance | Insurance purchase failed. |
| `CLAIM_SUBMISSION_FAILED` | Insurance | Claim submission failed. |
| `AUDIT_FAILED` | Insurance | The audit operation failed. |
| `OBSERVABILITY_ERROR` | Observability | The observability data could not be collected. |
| `MALFORMED_INPUT` | Simulation | Simulation input could not be parsed. |
| `MISSING_COLLATERALS` | Simulation | The simulation request has no collateral entries. |
| `SIMULATION_INPUT_TOO_LARGE` | Simulation | The request exceeds the supported input size. Reduce it before retrying. |
| `SIMULATION_ERROR` | Simulation | Simulation could not be completed. |

Simulation responses may include `DEFAULT_APPLIED`, `ZERO_LIQUIDATION_THRESHOLD`,
or `ZERO_COLLATERAL_FACTOR` as result warnings. These are not necessarily
request failures; interpret them with the simulation result and endpoint
schema.

## Client handling

- Treat the HTTP status as the transport-level outcome and `error.code` as the
  stable application-level category (`RPC_TIMEOUT` always indicates a timed-out
  upstream RPC call).
- Do not parse `error.message` for control flow; wording can change.
- Retry only transient conditions. Respect `Retry-After` for `429`; avoid
  automatically retrying non-idempotent writes unless an idempotency key is
  supported.
- For `500` responses, include `correlationId` (or `X-Correlation-ID`) and the
  request timestamp in support reports. Never include API keys or secrets.
- Contract invocation failures may carry a separate numeric `contractErrorCode`;
  see [market creation monitoring](./MARKET_CREATION_MONITORING.md) and the
  [contract error reference](./API_REFERENCE.md#core-data-types).

## Related documentation

- [API integration examples](./API_INTEGRATION_EXAMPLES.md) — request and
  response examples, authentication, rate limiting, and correlation IDs.
- [API reference](./API_REFERENCE.md) — versioning policy and contract
  entrypoints.
- [API authentication](./API_AUTHENTICATION.md) — API key and role behavior.