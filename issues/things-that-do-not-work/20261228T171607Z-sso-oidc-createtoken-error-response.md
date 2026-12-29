Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 85d853846727152690996de21eeb79b8866a7236

# An unsupported grantType is answered with InvalidRequestException instead of the modeled UnsupportedGrantTypeException

_Filed: 2026-12-28T17:16:07Z_
_Operation: CreateToken | Class: error-response_

> _Note: this issue was identified against the code base at commit `85d853846727152690996de21eeb79b8866a7236`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateToken` models `UnsupportedGrantTypeException`, whose documentation states exactly the condition "the grant type in the request is not supported by the service" and whose `error` member is documented to carry the OAuth code `unsupported_grant_type`. The handler never constructs that shape: a `grantType` naming no grant this operation serves falls through to `invalid_request(st::DESCRIPTION_INVALID_REQUEST)`, i.e. `InvalidRequestException` with `error: "invalid_request"`. The modeled shape is declared in the operation's error enum and is dead code — no path in the crate builds it (`grep -n 'UnsupportedGrantTypeException' src` matches only the generated enum variants and the shared struct definition), so a client switching on the error type or on the OAuth `error` code can never see the one the model reserves for this case.

## Evidence

Smithy model, `smithy_query(query="shape", shape="UnsupportedGrantTypeException")`: doc "Indicates that the grant type in the request is not supported by the service.", httpError 400, member `error`: "Single error code. For this exception the value will be `unsupported_grant_type`." The shape is bound to this operation (`OPERATIONS.md:31` lists `UnsupportedGrantTypeException (HTTP 400)` among CreateToken's errors).

The handler's fall-through, `services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/create_token.rs:309-318`:
```
// `grantType` is "one of the following values, depending on the grant type
// that you want" — the three grants above and no other
...
_ => Err(invalid_request(st::DESCRIPTION_INVALID_REQUEST)),
```
with `src/ops/create_token.rs:190-196` building `InvalidRequestException { error: Some("invalid_request"), .. }`.

The variant exists but is never constructed — `src/ops/create_token.rs:158`: `UnsupportedGrantTypeException(UnsupportedGrantTypeException),`; the only other matches in the crate are the sibling handlers' enums and `src/ops/types/shared_types.rs:86-88`.

Coverage: tests/all/create_token_grant_type.rs:97-132 (`assert_malformed_request`) pins the current `InvalidRequestException`/`invalid_request` answer; its stated reason (lines 5-11) argues from `CreateTokenRequest$grantType`'s value enumeration and never mentions the modeled `UnsupportedGrantTypeException` whose documentation names this exact condition.

## Steps to Reproduce

1. Register a client (POST /client/register) and keep the clientId/clientSecret.
2. POST /token with {clientId, clientSecret, grantType: "client_credentials"}.
3. Observe HTTP 400 with `__type` InvalidRequestException and `error: "invalid_request"`.
4. Expected per the model: the operation's `UnsupportedGrantTypeException` (HTTP 400) with `error: "unsupported_grant_type"`, the shape documented as "Indicates that the grant type in the request is not supported by the service."
