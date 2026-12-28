Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 3f8859bc68d1cba372f8f31cedb5d9c8566159d7

# The configuration-request admission decision (replay, then token-reuse conflict, then pending-request conflict) is written out twice, once per MPA operation

_Filed: 2026-12-27T15:52:23Z_
_Operation: PutMpaConfiguration | Class: maintainability_

> _Note: this issue was identified against the code base at commit `3f8859bc68d1cba372f8f31cedb5d9c8566159d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutMpaConfiguration` and `DeleteMpaConfiguration` each spell out the same three-step decision about whether a configuration request may be recorded: (1) if a `ClientToken` was supplied and the stored request replays it, return the stored answer; (2) else if the stored request carries that token, refuse `ConflictException` with `client_token_reused()`; (3) else if a request is still pending, refuse `ConflictException` with `configuration_request_pending(&pending.operation)`. The two copies differ only in the operation constant, the requested team passed to `replays`, and the success payload shaped from the stored session ARNs — the rule itself, its order and both refusals are identical, so the copies can drift.

This crate states the opposite convention everywhere else: a decision two sibling operations share is written ONCE in `state.rs` (or `state/mpa.rs`) and each handler keeps "only the mapping into its own operation's error enum" — `region_opt_target` and `Account::start_region_opt` for the two Region-opt operations, `alternate_contact_type_target` for the three alternate-contact operations, `validated_contact_information` for the contact structure. The MPA request-admission decision is the one shared rule that was not single-homed; a helper on `MpaConfiguration` (taking the operation, the optional requested team and the optional client token, and answering either "replay this record" or a `ConflictException`) would leave every response byte-identical.

## Evidence

Copy 1 — `src/ops/put_mpa_configuration.rs:232-264`:
```rust
        if let (Some(token), Some(request)) =
            (input.client_token.as_deref(), account.mpa.request.as_ref())
        {
            if request.replays(crate::state::PUT_MPA_CONFIGURATION_OPERATION, token, Some(&requested_team)) {
                return Ok(PutMpaConfigurationOutput { current_team_session_arn: request.current_team_session_arn.clone(), new_team_session_arn: request.new_team_session_arn.clone() });
            }
            if request.carries_token(token) {
                return Err(PutMpaConfigurationErrorModeled::ConflictException(crate::state::client_token_reused()).into());
            }
        }
        if let Some(started_by) = account.mpa.pending_request(now).map(|pending| pending.operation.clone()) {
            return Err(PutMpaConfigurationErrorModeled::ConflictException(crate::state::configuration_request_pending(&started_by)).into());
        }
```

Copy 2 — `src/ops/delete_mpa_configuration.rs:198-229`:
```rust
        if let (Some(token), Some(request)) =
            (input.client_token.as_deref(), account.mpa.request.as_ref())
        {
            if request.replays(crate::state::DELETE_MPA_CONFIGURATION_OPERATION, token, None) {
                return Ok(DeleteMpaConfigurationOutput { mpa_session_arn: request.current_team_session_arn.clone() });
            }
            if request.carries_token(token) {
                return Err(DeleteMpaConfigurationErrorModeled::ConflictException(crate::state::client_token_reused()).into());
            }
        }
        if let Some(started_by) = account.mpa.pending_request(now).map(|pending| pending.operation.clone()) {
            return Err(DeleteMpaConfigurationErrorModeled::ConflictException(crate::state::configuration_request_pending(&started_by)).into());
        }
```

The crate's own stated convention, `src/state.rs:723-730` (`region_opt_target`): "The ONE statement of that rule. `EnableRegion` and `DisableRegion` both decide through it ... so which Regions count as opt targets, and which refusal every other case earns, changes here alone and cannot drift between the two operations." Likewise `src/state.rs:658-663` (`alternate_contact_type_target`): "The ONE statement of that rule ... changes here alone and cannot drift between the three operations", and `src/state.rs:1493-1498` (`Account::start_region_opt`): "The ONE statement of that rule ... each keeping only the mapping into its own operation's error enum".

Tests that pin the behaviour a refactor must not change: `tests/all/account_settings.rs:1278-1356` (`a_configuration_change_the_accounts_state_refuses` — a second put while pending, a removal while pending, a removal with nothing to remove) and `tests/all/account_settings.rs:1358-1400` (`a_client_token_replays_its_own_configuration_request` — the replay and the token-reuse 409), plus `src/state/mpa/tests.rs:390-446` (`a_client_token_recognises_only_the_request_it_made`).

## Steps to Reproduce

1. Read src/ops/put_mpa_configuration.rs:232-264 and src/ops/delete_mpa_configuration.rs:198-229 side by side: the same replay / carries_token / pending_request sequence and the same two ConflictException payloads appear in both
2. Read src/state.rs:723-730, 658-663 and 1493-1498: the crate states that a decision two or three sibling operations share lives in ONE place with handlers keeping only the error-enum mapping
3. Change the admission rule (e.g. the order of the token-reuse and pending-request refusals) and note that it must be edited in two handler files
