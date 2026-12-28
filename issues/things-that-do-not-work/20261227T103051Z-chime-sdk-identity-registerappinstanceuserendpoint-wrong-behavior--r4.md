Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: aadef5e3e82e3e3742e749266ba823db4002b0b9

# The register's idempotency comment claims the token is resolved before every refusable precondition "exactly as both sibling create operations", but the handler resolves the AppInstanceUser precondition first

_Filed: 2026-12-27T10:30:51Z_
_Operation: RegisterAppInstanceUserEndpoint | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `aadef5e3e82e3e3742e749266ba823db4002b0b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RegisterAppInstanceUserEndpoint` is the one idempotent operation of this service whose `@idempotencyToken` is NOT resolved first, and three statements in this crate say the opposite.

The handler resolves the addressed `AppInstanceUser` in a guard block at src/ops/register_app_instance_user_endpoint.rs:252-264, and only afterwards resolves the spent `ClientRequestToken` at src/ops/register_app_instance_user_endpoint.rs:293-300. The comment sitting directly above that token lookup states the ordering rule the other way round: the token is resolved "BEFORE any precondition that can refuse this call" and "exactly as both sibling create operations resolve theirs before the parent and capacity refusals". The two sibling creates really do order it that way — `CreateAppInstanceUser` calls `token_replay` at line 231 and only reaches its parent refusal (`insert_user` -> `NoSuchAppInstance`) at line 268, and `CreateAppInstanceBot` calls `token_replay` at line 228 and reaches `insert_bot` at line 264 — so the "exactly as" is false of this handler: here the PARENT refusal comes first and the token second.

The comment 40 lines above it, in the same file, asserts the contradictory half: the user is "resolved FIRST", and "FIRST is before every OTHER member of the request is resolved". `ClientRequestToken` is another member of the request. Both comments cannot describe the same code; the code implements the second one. A third statement, the integration suite dedicated to this very rule, repeats the first one: "that answer is resolved before every precondition the call can be refused on, so a change made to the world after the first call was served cannot turn an honest retry into a failure" — while the suite only ever exercises the Pinpoint-application precondition, never the user one.

It is not only prose. The crate states, as a RULE pinned by a test, that "a token already associated with an endpoint and presented again under ANOTHER user is a mismatched reuse refused `ConflictException` (HTTP 409)". Because the user is resolved first, that rule silently stops applying as soon as the other user ARN is one this service holds no live user for: the call is answered 400 `BadRequestException`/`NotFound` instead of the 409 the rule names, whereas the two creates answer 409 for the analogous input (a spent token presented with a parent ARN that does not resolve — the parent ARN is part of their fingerprint, so `token_replay` reports `Mismatch` before `insert_user`/`insert_bot` is ever asked).

The user-first ORDER itself is pinned by a test with a stated reason (tests/all/endpoint_resolves_its_pinpoint_application.rs:637-642) and must not change; what is wrong is that three places in the crate state a rule the handler under them does not implement, so the next reader auditing "which precondition does an already-spent token outrank?" is told, in the comment attached to the token lookup, that it outranks all of them.

## Evidence

The code — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/register_app_instance_user_endpoint.rs:252-264 (the user precondition, FIRST):
```
        {
            let store = state.lock();
            if store.user(&input.app_instance_user_arn).is_none() {
                // Which class an ARN this service holds no resource under earns, and the
                // `Code` and sentence it carries, is the crate's ONE unresolved-ARN rule.
                return Err(unresolved_user_refusal(crate::state::unresolved_arn_refusal(
                    &store,
                    crate::state::AddressedResource::AppInstanceUser,
                    &input.app_instance_user_arn,
                ))
                .into());
            }
        }
```
and src/ops/register_app_instance_user_endpoint.rs:293-300 (the token, SECOND):
```
        {
            let store = state.lock();
            if let Some(answer) =
                spent_token_answer(&store, &input.client_request_token, &fingerprint)
            {
                return answer.map_err(Into::into);
            }
        }
```

The claim it breaks, attached to that very lookup — src/ops/register_app_instance_user_endpoint.rs:287-292:
```
        // The token is resolved BEFORE any precondition that can refuse this call — the
        // Pinpoint application below — exactly as both sibling create operations resolve
        // theirs before the parent and capacity refusals: what an already-spent token owes
        // was settled by the register it made, so a change made to the world afterwards
        // must not turn an honest retry into a failure. The guard is taken for this one
        // lookup and released again before the hop below, which awaits.
```

The contradictory claim in the same file — src/ops/register_app_instance_user_endpoint.rs:239-248:
```
        // An endpoint exists only under an `AppInstanceUser`, and that ARN is the
        // caller's own choice rather than anything this service minted, so it is
        // resolved FIRST and reported absent exactly as every other user-keyed
        // operation of this service reports it.
        //
        // FIRST is before every OTHER member of the request is resolved — the `ResourceArn`
        // below included: the user is the resource this call is addressed to (the
        // operation's `@httpLabel`), so what this store holds under that ARN decides the
        // refusal on its own, and no other member can change which refusal an absent user
        // earns.
```

The two sibling creates the comment appeals to really do put the token first:
* src/ops/create_app_instance_user.rs:231 `match state.token_replay(Self::NAME, &input.client_request_token, &fingerprint) {` versus src/ops/create_app_instance_user.rs:268 `match state.insert_user(record) {` whose `crate::state::InsertUser::NoSuchAppInstance` arm (line 275) is the parent refusal.
* src/ops/create_app_instance_bot.rs:228 `match state.token_replay(...)` versus src/ops/create_app_instance_bot.rs:264 `match state.insert_bot(record) {` with `InsertBot::NoSuchAppInstance` at line 271.

The third statement of the same rule — tests/all/endpoint_register_retry_outlives_its_application.rs:6-10:
```
//! RULE: a create whose `@idempotencyToken` this service has already spent answers from the
//! request that token MADE — the resource it minted for a byte-identical repeat, the modelled
//! conflict for a repeat carrying different members — and that answer is resolved before every
//! precondition the call can be refused on, so a change made to the world after the first call
//! was served cannot turn an honest retry into a failure.
```

The behavioural rule the ordering narrows — tests/all/user_endpoint_registration.rs:711-716:
```
/// RULE: the `AppInstanceUser` a register is addressed to is one of the parameters of the
/// request its `ClientRequestToken` stands for, so a token already associated with an
/// endpoint and presented again under ANOTHER user is a mismatched reuse refused
/// `ConflictException` (HTTP 409) that registers nothing — while a fresh token under that
/// other user registers as usual, and the reused token is free again once the endpoint it
/// minted is gone.
```
That suite's `a_reused_token_addressed_to_another_user_is_refused` (tests/all/user_endpoint_registration.rs:718) only drives LIVE other-users (`sibling`, `stranger`), so nothing pins the answer when the other user ARN resolves to nothing.

Test coverage of the behaviour that is correct and must not change: tests/all/endpoint_resolves_its_pinpoint_application.rs:655 `a_register_resolves_its_app_instance_user_before_its_pinpoint_application` (whose RULE at lines 637-642 states the user is resolved "BEFORE it resolves any other member of the request"), and tests/all/endpoint_register_retry_outlives_its_application.rs:139 / :249 / :313 for the token-before-Pinpoint half.

## Steps to Reproduce

1. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/register_app_instance_user_endpoint.rs:287-292 — the comment above the token lookup states the token is resolved "BEFORE any precondition that can refuse this call ... exactly as both sibling create operations resolve theirs before the parent and capacity refusals"
2. Read the same file at lines 239-264 — the `AppInstanceUser` precondition is resolved in a guard block that returns the unresolved-ARN refusal, and the comment above it states "FIRST is before every OTHER member of the request is resolved"
3. Read the same file at lines 293-300 — `spent_token_answer` runs only after that block, so the parent precondition outranks the token
4. grep -n 'token_replay\|insert_user(\|insert_bot(' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance_user.rs services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance_bot.rs — both creates call `token_replay` (231 / 228) before their parent refusal (268 / 264), the order the register's comment claims to copy
5. Observe the consequence the crate's own rule names: register an endpoint under a live user with token T; present T again, unchanged, against an `AppInstanceUserArn` this service holds no live user for (e.g. `<AppInstanceArn>/user/nobody`). Expected by tests/all/user_endpoint_registration.rs:711-716 and by the comment at lines 287-292 (a spent token presented under ANOTHER user is a mismatched reuse): 409 `ConflictException` with `Code` `Conflict`. Actual: 400 `BadRequestException` with `Code` `NotFound`, "AppInstanceUser <arn> does not exist" — while `CreateAppInstanceUser`/`CreateAppInstanceBot` answer 409 for the analogous spent-token-plus-unresolvable-parent input
