Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: bbb502f5670ebb2359be8eadd4d34882c30e1304

# An unsupported grantType answers InvalidClientException (401) instead of the modelled UnsupportedGrantTypeException

_Filed: 2026-12-28T03:30:56Z_
_Operation: CreateTokenWithIAM | Class: error-response_

> _Note: this issue was identified against the code base at commit `bbb502f5670ebb2359be8eadd4d34882c30e1304`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UnsupportedGrantTypeException` is declared on this operation and documented as the refusal for exactly this condition — "the grant type in the request is not supported by the service" — but the handler never constructs it anywhere in the crate. A `grantType` outside the four grants the operation serves falls through to `invalid_client()`, so the service answers HTTP 401 with `invalid_client` for a problem that is entirely about the grant type and not about any credential (the request shape models no client secret at all). The crate even carries a helper whose own doc names the grant-type refusal of RFC 6749 (`unauthorized_client`, "the authenticated client is not authorized to use this authorization grant type") while the dispatch below uses the credential refusal instead.

## Evidence

Model — the operation declares `UnsupportedGrantTypeException (HTTP 400)` (services/service-com-amazonaws-ssooidc-awsssooidcservice/OPERATIONS.md:38) and its documentation reads: "Indicates that the grant type in the request is not supported by the service." (reproduced at services/.../src/ops/create_token_with_iam.rs:161-162).
The variant is declared and never built — create_token_with_iam.rs:197: "UnsupportedGrantTypeException(UnsupportedGrantTypeException),"; `grep -rn 'UnsupportedGrantTypeException' src` matches only this enum declaration, the sibling enums and the shape definition in src/ops/types/shared_types.rs:86-88 — no construction site exists.
What the handler answers instead — create_token_with_iam.rs:460: "_ => Err(invalid_client())," with create_token_with_iam.rs:253-258: "fn invalid_client() -> CreateTokenWithIAMError {\n    CreateTokenWithIAMErrorModeled::InvalidClientException(InvalidClientException { error: Some(\"invalid_client\".to_string()), ... })" — HTTP 401 per OPERATIONS.md:38.
Same-file inconsistency — create_token_with_iam.rs:305-309: "/// `UnauthorizedClientException` (400): the client the request names exists and is not /// authorized to make this exchange — RFC 6749 §5.2's `unauthorized_client`, \"the /// authenticated client is not authorized to use this authorization grant type\"."
Covered today by tests/all/create_token_with_iam_grant_type.rs:176-190 (`assert_unusable_client`), which pins the 401.

## Steps to Reproduce

1. RegisterClient to obtain a clientId.
2. POST /token?aws_iam=t with {"clientId": <clientId>, "grantType": "client_credentials"}.
3. Observed: HTTP 401, `InvalidClientException`, `error` = "invalid_client".
4. Modelled: `UnsupportedGrantTypeException` (HTTP 400) — "Indicates that the grant type in the request is not supported by the service."
