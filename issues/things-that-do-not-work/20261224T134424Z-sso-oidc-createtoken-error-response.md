Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 42996883405deea271f613af3a6e5c912608e738

# An unsupported grantType never answers UnsupportedGrantTypeException, and the two token operations answer two different classes for it

_Filed: 2026-12-24T13:44:24Z_
_Operation: CreateToken | Class: error-response_

> _Note: this issue was identified against the code base at commit `42996883405deea271f613af3a6e5c912608e738`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both token operations declare `UnsupportedGrantTypeException`, and the crate even defines the fixed `error_description` for that class, but no code path in the crate ever constructs it. `CreateToken` answers a `grantType` outside the three it serves with `InvalidRequestException` (400, `invalid_request`), while `CreateTokenWithIAM` answers the identical condition with `InvalidClientException` (401, `invalid_client`). So the one modelled class whose documented trigger is exactly this condition is dead in this crate, and the two siblings disagree about what the condition even is.

## Evidence

The modelled trigger (`smithy_query(query="operation",operation="CreateToken")`, and quoted into the handler at `src/ops/create_token.rs:123-124`): "`UnsupportedGrantTypeException` (HTTP 400) — Indicates that the grant type in the request is not supported by the service." The variant is declared at `src/ops/create_token.rs:155` and `src/ops/create_token_with_iam.rs:192`.

The crate declares the fixed text for that class and uses it nowhere — `src/state.rs:214-216`:
```
/// A `grantType` outside the ones the operation serves
/// (`unsupported_grant_type`).
pub const DESCRIPTION_INVALID_GRANT_TYPE: &str = "Invalid grant type provided";
```
(`grep -rn 'DESCRIPTION_INVALID_GRANT_TYPE\|UnsupportedGrantTypeException' services/service-com-amazonaws-ssooidc-awsssooidcservice/src` finds only the constant's definition, the enum variants and the generated shape — no construction site.)

What the two handlers answer instead, for the same condition:
`src/ops/create_token.rs:282`: `        _ => Err(invalid_request(st::DESCRIPTION_INVALID_REQUEST)),`
`src/ops/create_token_with_iam.rs:441`: `        _ => Err(invalid_client()),` — which is HTTP 401 `invalid_client` (`src/ops/create_token_with_iam.rs:250-256`).

Test coverage: `tests/all/create_token_grant_type.rs:97-132` pins 400/`InvalidRequestException` and `tests/all/create_token_with_iam_grant_type.rs:5-12` pins 401/`InvalidClientException` for the same class of value, so fixing this touches both suites.

## Steps to Reproduce

1. POST /client/register to mint a clientId/clientSecret.
2. POST /token with {"clientId":…,"clientSecret":…,"grantType":"client_credentials"} — observe 400 `InvalidRequestException` / `invalid_request`, not `UnsupportedGrantTypeException`.
3. POST /token?aws_iam=t with {"clientId":…,"grantType":"client_credentials"} — observe 401 `InvalidClientException` / `invalid_client` for the same condition.
4. grep the crate for `UnsupportedGrantTypeException`: it is declared by both error enums and constructed by no handler, and `DESCRIPTION_INVALID_GRANT_TYPE` has no reader.
