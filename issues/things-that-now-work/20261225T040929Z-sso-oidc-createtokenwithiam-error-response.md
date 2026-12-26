Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 95b0710a84d679846c6c7a1bfcf540afdb4b1551

# An unsupported grantType is refused as InvalidClientException (401) although the request carries no client credential and the model declares UnsupportedGrantTypeException for exactly that case

_Filed: 2026-12-25T04:09:29Z_
_Operation: CreateTokenWithIAM | Class: error-response_

> _Note: this issue was identified against the code base at commit `95b0710a84d679846c6c7a1bfcf540afdb4b1551`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateTokenWithIAM` answers a `grantType` outside the four it serves with `InvalidClientException`, HTTP 401. The model documents that shape as being about the credential members: "Indicates that the clientId or clientSecret in the request is invalid" — but `CreateTokenWithIAMRequest` models NO `clientSecret` at all, and the refusal is returned even when `clientId` names a registration this service minted, so nothing the shape documents is actually wrong with the request. The model declares `UnsupportedGrantTypeException` (HTTP 400) for this very operation, documented as "Indicates that the grant type in the request is not supported by the service" — the exact condition the `_` arm detects — and that shape is constructed nowhere in the crate.

The same condition is also answered two different ways inside this one crate: `CreateToken` returns `InvalidRequestException` (400) for an unserved `grantType`, while `CreateTokenWithIAM` returns `InvalidClientException` (401), so an SDK sees a different status and a different error class for the identical mistake on the same route (`/token` vs `/token?aws_iam=t`).

## Evidence

Model: `smithy_query(query="doc",shape="com.amazonaws.ssooidc#UnsupportedGrantTypeException")` → "Indicates that the grant type in the request is not supported by the service."; `smithy_query(query="doc",shape="com.amazonaws.ssooidc#InvalidClientException")` → "Indicates that the clientId or clientSecret in the request is invalid. For example, this can occur when a client sends an incorrect clientId or an expired clientSecret."; `smithy_query(query="operation",operation="CreateTokenWithIAM")` lists `UnsupportedGrantTypeException` (httpError 400) among its errors and shows the input has no `clientSecret` member.

Handler: `services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/create_token_with_iam.rs:438-445`:
```
        // Any other value names a grant flow this operation does not serve: the
        // device-code grant, ... No application ARN can have such a
        // grant configured, so the request authenticates no client of this
        // endpoint and is refused as that, before any record is read.
        _ => Err(invalid_client()),
```
with `invalid_client()` at `src/ops/create_token_with_iam.rs:253-259` building `InvalidClientException` (401).

Sibling disagreement in the same crate — `src/ops/create_token.rs:285`:
```
        _ => Err(invalid_request(st::DESCRIPTION_INVALID_REQUEST)),
```
Neither handler ever constructs `UnsupportedGrantTypeException`, although all three implemented operations declare the variant (`src/ops/create_token.rs:158`, `src/ops/create_token_with_iam.rs:195`, `src/ops/register_client.rs:144`).

Test coverage: `tests/all/create_token_with_iam_grant_type.rs:5-12` pins the current 401 answer, and `tests/all/create_token_grant_type.rs:5-11` pins the sibling's 400 `InvalidRequestException`.

## Steps to Reproduce

1. POST /client/register to obtain a clientId.
2. POST /token?aws_iam=t with {"clientId": <that clientId>, "grantType": "client_credentials"}.
3. Observe HTTP 401 with InvalidClientException / error "invalid_client", although the clientId is valid and the shape models no clientSecret.
4. POST /token with the same unsupported grantType and a valid clientId/clientSecret: HTTP 400 InvalidRequestException — the two sibling handlers answer the same condition differently, and neither uses the modeled UnsupportedGrantTypeException.
