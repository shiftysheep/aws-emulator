Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 170bee55d35bc24295751d0e003fc76098eaf899

# CreateTokenWithIAM never narrows the granted scopes to the entitling application's, so a request naming no `scope` is issued scopes that application does not carry

_Filed: 2026-12-25T18:48:57Z_
_Operation: CreateTokenWithIAM | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `170bee55d35bc24295751d0e003fc76098eaf899`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler reads `registration_entitled_scopes` for the requesting client and then uses it for ONE thing: a `scopes_within_grant` gate over the REQUESTED scopes. That gate is vacuous when the request names no `scope` member (`scopes_within_grant` returns true for an empty `requested`), and neither grant arm narrows the set it finally grants. So:

* token exchange with no `scope`: the minted token carries the SUBJECT token's full scope set — a set that belongs to a different client or application and was never read against the requester's entitling application. A requester whose application is configured only with `openid` is handed a token carrying `aws` as well.
* refresh rotation with no `scope`: the minted token carries the stored grant's full scope set even after an administrator removed a scope from the entitling application.

The sibling path in this same crate does the narrowing: `CreateToken`'s device-code arm calls `st::scopes_restricted_to(scopes, &entitled_scopes)` with a comment stating exactly why a set that was not requested must still be narrowed. That helper exists in this crate and is called from that one line only; this handler computes `entitled_scopes` and then drops it.

## Evidence

This handler's own comment states the rule it then applies only to the requested set — services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/create_token_with_iam.rs:554-560:
```
        // "At authorization, the scopes ... available to this client will be restricted by
        // this application resource" (`RegisterClientRequest$entitledApplicationArn`): a
        // scope the entitled application is not configured with is outside what this client
        // may be granted, whatever its registration or the grant it spends named.
        if !st::scopes_within_grant(&entitled_scopes, &requested_scopes) {
            return Err(invalid_scope());
        }
```
and the gate is vacuous for an empty request — src/state.rs:420-422:
```
pub fn scopes_within_grant(granted: &[String], requested: &[String]) -> bool {
    granted.is_empty() || requested.iter().all(|scope| granted.contains(scope))
}
```

The token-exchange arm then grants the subject token's set unnarrowed — src/ops/create_token_with_iam.rs:650-654:
```
                let scopes = if requested_scopes.is_empty() {
                    subject.scopes.clone()
                } else {
                    requested_scopes.clone()
                };
```
(and the refresh arm hands `None` to `rotate_refresh_token`, src/ops/create_token_with_iam.rs:577-584, which keeps `grant.scopes.clone()` — src/state.rs:1207-1215).

The sibling handler DOES narrow, with the reason written out — src/ops/create_token.rs:460-463:
```
                // …and the set finally granted is narrowed to that application's scopes,
                // so a registration that asked for none is granted only what it is
                // entitled to rather than everything it registered.
                let scopes = st::scopes_restricted_to(scopes, &entitled_scopes);
```
The helper already exists — src/state/entitled_application.rs:88-96 — and `grep -n 'scopes_restricted_to' src/` finds exactly one call site in the crate (src/ops/create_token.rs:463), never in create_token_with_iam.rs, which computes `entitled_scopes` at src/ops/create_token_with_iam.rs:506-507 and uses it only in the gate above.

The crate's own test states the rule as a RULE for every endpoint — tests/all/entitled_application.rs:462-469:
```
/// RULE: the restriction is the application's configuration as it stands AT AUTHORIZATION,
/// not a copy taken when the registration was made — so a scope an administrator removes
/// from the entitling application is no longer available to the registration, on every
/// endpoint that issues a token for it.
```
…but every row of that test sends an explicit `scope` (tests/all/entitled_application.rs:504, 518), so the no-`scope` case is uncovered.

## Steps to Reproduce

1. Create an IAM Identity Center application configured with access scopes `["openid"]` and RegisterClient a client naming it as `entitledApplicationArn`.
2. Obtain an access token for ANOTHER client that carries scopes `["openid","aws"]` (device flow against a client with those scopes).
3. POST /token?aws_iam=t with `{clientId:<entitled client>, grantType:"urn:ietf:params:oauth:grant-type:token-exchange", subjectToken:<that access token>}` and NO `scope` member.
4. Observe HTTP 200 with `scope: ["openid","aws"]`: the requester is granted `aws`, a scope its entitling application is not configured with, because the gate at src/ops/create_token_with_iam.rs:558 compares only the (empty) requested set and no arm calls `st::scopes_restricted_to`.
5. Same with the refresh grant: issue a pair while the application carries `["openid","aws"]`, narrow the application to `["openid"]`, then rotate with no `scope` — the new token still carries `aws`, while the same request naming `scope:["aws"]` is refused `InvalidScopeException`.
