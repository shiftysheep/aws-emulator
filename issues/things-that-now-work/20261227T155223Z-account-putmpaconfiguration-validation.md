Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 3f8859bc68d1cba372f8f31cedb5d9c8566159d7

# A ClientToken retried with a different RequesterComment replays the original answer instead of the documented ConflictException

_Filed: 2026-12-27T15:52:23Z_
_Operation: PutMpaConfiguration | Class: validation_

> _Note: this issue was identified against the code base at commit `3f8859bc68d1cba372f8f31cedb5d9c8566159d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both multi-party-approval configuration operations implement `ClientToken` idempotency by comparing the stored request's parameters against the retry's. The comparison covers the operation and the requested team (ARN + protected-actions version) but NOT `RequesterComment`, which no handler ever reads and the store never holds: `requester_comment` appears only in the generated input structs (`src/ops/types/put_mpa_configuration_types.rs:20`, `src/ops/types/delete_mpa_configuration_types.rs:18`) and is matched by nothing in `src/`.

Consequence: a second `PutMpaConfiguration` carrying the SAME `ClientToken` but a DIFFERENT `RequesterComment` is recognised as a retry by `MpaConfigurationRequest::replays` and answered 202 with the original session ARNs, although the member's own documentation says that reusing a client token with different parameters is a `ConflictException`. `RequesterComment` is one of the four parameters of the request, so such a call is "the same client token with different parameters".

The same hole exists on `DeleteMpaConfiguration`, where it swallows the rule entirely: `RequesterComment` is that operation's ONLY parameter besides the token, so `replays(DELETE_MPA_CONFIGURATION_OPERATION, token, None)` is true for every delete retry carrying the token, and the `carries_token` conflict branch below it can only ever fire when the stored request came from `PutMpaConfiguration`. The fix belongs in the shared helper (`MpaConfigurationRequest`), which both handlers call.

## Evidence

Model (quoted verbatim in the handler's own header, `src/ops/put_mpa_configuration.rs:55-60`, and from smithy_query doc of `PutMpaConfigurationRequest$ClientToken`):
  "A unique, case-sensitive identifier that you provide to ensure the idempotency of the request. If you retry a request with the same client token and the same parameters, the operation returns the result of the original request without an error and doesn't start new approval sessions. If you use the same client token with different parameters, the operation returns a ConflictException."

Model, `PutMpaConfigurationRequest$RequesterComment`: "An optional comment, up to 200 characters, that the approvers see with the approval request. Use it to explain why you're making the change." (len ..200, `@sensitive`).

Code — the comparison, `src/state/mpa.rs:284-293`:
```rust
    pub fn replays(
        &self,
        operation: &str,
        client_token: &str,
        requested_team: Option<&MpaTeam>,
    ) -> bool {
        self.client_token.as_deref() == Some(client_token)
            && self.operation == operation
            && self.requested_team.as_ref() == requested_team
    }
```
No `RequesterComment` is held on the record at all (`MpaConfigurationRequest`'s fields, `src/state/mpa.rs:184-218`: operation, client_token, requested_team, current_team_session_arn, new_team_session_arn, status, started_at, completed_at, decides_at).

Code — the handler, `src/ops/put_mpa_configuration.rs:232-251`:
```rust
        if let (Some(token), Some(request)) =
            (input.client_token.as_deref(), account.mpa.request.as_ref())
        {
            if request.replays(
                crate::state::PUT_MPA_CONFIGURATION_OPERATION,
                token,
                Some(&requested_team),
            ) {
                return Ok(PutMpaConfigurationOutput { .. });
            }
            if request.carries_token(token) {
                return Err(PutMpaConfigurationErrorModeled::ConflictException(
                    crate::state::client_token_reused(),
                )
                .into());
            }
```
The handler's only uses of the input are `input.mpa_approval_team_arn`, `input.protected_actions_version` and `input.client_token` (lines 196-199, 232, 291) — `input.requester_comment` is read nowhere.

Test coverage today: `tests/all/account_settings.rs:1358-1400` (`a_client_token_replays_its_own_configuration_request`) retries with a byte-identical body and then reuses the token with a different `MpaApprovalTeamArn`; no row varies `RequesterComment`, so the gap is unpinned. `src/state/mpa/tests.rs:390-446` likewise varies only the operation and the team.

## Steps to Reproduce

1. POST /putMpaConfiguration with {"MpaApprovalTeamArn": "arn:aws:mpa:us-east-1:000000000000:approval-team/root-access", "ProtectedActionsVersion": "V1", "ClientToken": "11111111-2222-3333-4444-555555555555", "RequesterComment": "enabling mpa"} — answers 202 with NewTeamSessionArn
2. POST /putMpaConfiguration again with the SAME ClientToken and the same team but "RequesterComment": "a completely different reason"
3. Observed: 202 replaying the first answer (the request record carries no comment, so `replays` returns true)
4. Expected per the quoted ClientToken documentation: 409 ConflictException, because the token was used with different parameters
5. Same with /deleteMpaConfiguration: two calls with one ClientToken and different RequesterComment values always replay, so the documented conflict is unreachable for that operation
