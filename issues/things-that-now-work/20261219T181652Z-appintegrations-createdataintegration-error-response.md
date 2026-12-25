Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 660d980a8eebfdbf396c58c52d35123ff529227e

# The KmsKey refusal is answered after the stored-state refusals, breaking the request-before-state precedence rule this handler states for its sibling check

_Filed: 2026-12-19T18:16:52Z_
_Operation: CreateDataIntegration | Class: error-response_

> _Note: this issue was identified against the code base at commit `660d980a8eebfdbf396c58c52d35123ff529227e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateDataIntegration` computes two refusals grounded in the REQUEST's own members — the `SourceURI` rule (`crate::state::data_integration_source_problem`) and the `KmsKey` rule (the `DescribeKey` lookup) — and two grounded in STORED state (the duplicate `Name` and the store's ceiling, both inside `refusal_from_state`). The handler's own comment states the precedence rule the crate established and a fixed issue pinned: "judging the request before the state it would collide with is what lets the refusal name the member the caller has to fix, whatever else is stored". It then applies that rule to the `SourceURI` check only: `refusal_from_state` is evaluated at `src/ops/create_data_integration.rs:346-351`, BEFORE the KMS lookup at `:354`.

So a create that both reuses a taken `Name` and names a `KmsKey` KMS cannot resolve is refused with `DuplicateResourceException` (HTTP 409, "A data integration named … already exists."), and the key — the member the caller must actually fix, because the name may legitimately be renamed while an unresolvable key can never succeed — is never reported. The sibling `SourceURI` defect in the identical situation IS reported (pinned by `tests/all/request_judged_before_stored_state.rs:183-233`), so the two request-level rules of one handler are ordered oppositely against the same stored-state refusals. Nothing forces that ordering: the KMS lookup is placed after the first `refusal_from_state` only so that no store guard is held across the `await`, and the lookup needs no store guard at all.

## Evidence

The precedence rule, stated by this handler — `services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/ops/create_data_integration.rs:325-330`:

        // The DATA SOURCE this integration is to pull from is the service's to accept
        // before anything is written: a source it declines means no DataIntegration, so
        // the name this call asked for is still free and `ListDataIntegrations` never
        // reports it. It depends on neither the store nor KMS, so it is answered FIRST:
        // judging the request before the state it would collide with is what lets the
        // refusal name the member the caller has to fix, whatever else is stored.

The order the code actually uses — `src/ops/create_data_integration.rs:342-369`, the stored-state refusals first and the request's `KmsKey` only afterwards:

        // The checks that only read state run under the lock and then release it: the
        // KMS lookup below is awaited, and a store guard is not held across an await.
        ...
        if let Some(answer) = {
            let state = state.lock();
            refusal_from_state(&state, &input)
        } {
            return answer;
        }

        let region = crate::state::request_region(ctx.parts());
        if let KeyLookup::Unresolvable(reason) =
            describe_kms_key(ctx, &region, &input.kms_key).await
        {

and what `refusal_from_state` contains — `src/ops/create_data_integration.rs:444-446`:

        idempotent_replay(state, input.client_token.as_deref())
            .or_else(|| duplicate_name(state, &input.name).map(Err))
            .or_else(|| quota_exceeded(state).map(Err))

with `duplicate_name` answering the 409 at `:495-510` ("A data integration named {name} already exists.").

The crate-wide rule, stated in its own test suite — `tests/all/request_judged_before_stored_state.rs:3-8`:

    //! End-to-end tests for the ORDER in which this service's write paths refuse a request:
    //! a refusal grounded in the REQUEST'S OWN members is answered before a refusal grounded
    //! in the stored state the request would collide with (a name another record holds, a
    //! resource that has already been associated, the store's ceiling), so a request that is
    //! invalid in itself is refused with the member the caller has to fix whatever else is
    //! stored.

Test coverage: the rule is pinned for the `SourceURI` member and for it only — `tests/all/request_judged_before_stored_state.rs:202-215` asserts "expected the source rule's HTTP 400 InvalidRequestException rather than the duplicate name's 409". No test sends a create that is BOTH a duplicate name and carries an unresolvable `KmsKey`: every row of `sources_beneath_the_bucket()` varies the `SourceURI` while `KmsKey` is always `emulator.create_kms_key(REGION)` (`:185`, `:204`), so the KMS branch is never reached in a collision case.

## Steps to Reproduce

1. Mount AppIntegrations beside the KMS emulator and create a key; POST /dataIntegrations with {"Name":"taken","KmsKey":"<that key>"} — HTTP 200.
2. POST /dataIntegrations with {"Name":"taken","KmsKey":"arn:aws:kms:us-east-1:123456789012:key/00000000-0000-0000-0000-000000000000"} — observe HTTP 409 DuplicateResourceException "A data integration named taken already exists."; the unresolvable KmsKey is never mentioned.
3. Compare the sibling request-level rule in the same situation: POST /dataIntegrations with {"Name":"taken","KmsKey":"<the good key>","SourceURI":"s3://feed-bucket/accounts"} — observe HTTP 400 InvalidRequestException naming the SourceURI rather than the duplicate name (pinned by tests/all/request_judged_before_stored_state.rs:202-222).
4. Observe that both refusals are grounded in members of the request, yet src/ops/create_data_integration.rs:346-351 answers the stored-state refusals before the KmsKey one at :354-369, contradicting the rule the same file states at :325-330.
