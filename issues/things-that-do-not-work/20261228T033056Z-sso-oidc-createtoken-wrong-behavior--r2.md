Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: bbb502f5670ebb2359be8eadd4d34882c30e1304

# `scope` is given effect on CreateToken although the model states it has none

_Filed: 2026-12-28T03:30:56Z_
_Operation: CreateToken | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bbb502f5670ebb2359be8eadd4d34882c30e1304`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateTokenRequest$scope` is documented as having NO effect, with the access token always carrying all scopes configured at registration. The handler instead makes `scope` decisive: a requested scope outside the registration's own `scopes` is refused with `InvalidScopeException` (HTTP 400), and a request that does name scopes is issued a token narrowed to exactly those. So a caller that passes a scope list gets either a 400 or a token narrower than the registration — both the opposite of what the member's own documentation states, which the handler's module doc even reproduces verbatim above the code that breaks it.

## Evidence

Model — smithy_query(query="doc", shape="com.amazonaws.ssooidc#CreateTokenRequest", member="scope"): "The list of scopes for which authorization is requested. This parameter has no effect; the access token will always include all scopes configured during client registration." (Contrast `CreateTokenWithIAMRequest$scope`, which IS modelled as effective: "The access token that is issued is limited to the scopes that are granted.")
The handler repeats the sentence — services/.../src/ops/create_token.rs:77-79: "//! * `scope` (Scopes) — The list of scopes for which authorization is requested. This\n//!   parameter has no effect; the access token will always include all scopes configured\n//!   during client registration."
And then acts on it — create_token.rs:395-398: "let requested_scopes = input.scope.clone().unwrap_or_default();\nif !client.allows_scopes(&requested_scopes) {\n    return Err(invalid_scope());\n}" and create_token.rs:475-479: "let scopes = if requested_scopes.is_empty() {\n    client.scopes.clone()\n} else {\n    requested_scopes\n};" (the refresh arm passes the same list as `narrowed` at create_token.rs:520).
Tests pin the refusal/narrowing for this operation (tests/all/scope_downscoping_rule.rs:338-373 `a_refresh_through_create_token_is_bounded_by_its_grant`, tests/all/entitled_application.rs:410-455 polling CreateToken with `poll["scope"]`), whose stated reason is "One rule decides which scopes a token may be issued for" — a rule the model states only for `CreateTokenWithIAM`, and explicitly denies for `CreateToken`.

## Steps to Reproduce

1. RegisterClient with `scopes`: ["sso:account:access"].
2. Run StartDeviceAuthorization, approve the user code, then POST /token with grantType=urn:ietf:params:oauth:grant-type:device_code, the deviceCode and "scope": ["codewhisperer:completions"].
3. Observed: HTTP 400 InvalidScopeException / `invalid_scope`. Modelled: the member "has no effect" and the token carries all scopes configured at registration.
4. Repeat with "scope": [] vs a one-element subset of the registration's scopes and read `access_tokens[<accessToken>].scopes` from the store: the persisted scope set changes with the request, which the member is documented not to do.
