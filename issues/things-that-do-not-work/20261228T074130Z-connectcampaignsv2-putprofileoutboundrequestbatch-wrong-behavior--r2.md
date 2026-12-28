Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 1133122ce4d65be3ccceb6b461bede1fd1cd1087

# The batch handlers' "the two differ only in …" census is still incomplete in the other direction, and the shared rule's own home names a third item neither header lists

_Filed: 2026-12-28T07:41:30Z_
_Operation: PutProfileOutboundRequestBatch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1133122ce4d65be3ccceb6b461bede1fd1cd1087`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`put_profile_outbound_request_batch.rs`'s module header closes its statement of the shared dial-gate rule with an EXHAUSTIVE claim about what is per-operation between the two batch handlers: "the two differ only in which buffer they write and in the per-request failure catalog they report through." That claim is false for the crate as it stands, in three ways a reader can check in this crate alone:

1. `PutOutboundRequestBatch` runs an input-validation step the profile handler has no counterpart for — `crate::state::channel_subtype_parameters_violation` over every request of the batch, refusing the whole batch as a `ValidationException` before the campaign is resolved. The profile handler's `handle` body opens straight into `service_state`.
2. `PutOutboundRequestBatch` applies a per-request CHANNEL gate (`crate::state::dials_requested_channel`) that reports `InvalidInput` for a channel the campaign is not configured for. The profile batch has no such gate, so "the per-request failure catalog" is not the only per-request difference: the set of per-request OUTCOMES differs too.
3. Only `PutOutboundRequestBatch`'s refusal body is double-encoded. `src/service/validation.rs` keys that envelope on the operation (`DOUBLE_ENCODED_REFUSAL_OPERATION`), and the sibling header states it as a fact of that operation — so a third difference is documented two files away while this header says there are only two.

On top of that, the one home of the rule — `dialable_campaign` on the store — states the per-operation set as THREE items ("which buffer it writes, the per-request failure catalog it reports through, and the mapping from a rejection to the error variant its model declares"), the profile header states two (dropping the error-variant mapping), and the dial header states two different ones (dropping the buffer). One rule, three statements, three different lists.

This is the SECOND drift of this same sentence: the already-fixed issue 20261216T163638Z removed a listed difference that did not exist ("in how each words its not-found refusal"). The fix trimmed the list but kept the exhaustive "only", leaving a claim that is now wrong in the opposite direction. The hazard is the one that fix was written to prevent: a maintainer who trusts the "only" concludes the two handlers are otherwise interchangeable and, for example, drops the dial batch's `channel_subtype_parameters_violation` or its channel gate as handler-local noise, or extends a change to both handlers that only one may take.

The fix is doc-only: either drop the exhaustive "only" framing from the handler headers and point at the gate's own statement, or complete the list (buffer, per-request failure catalog AND per-request outcome set, the error-variant mapping, the request-validation step, and the double-encoded envelope). No response, no handler branch and no assertion changes.

## Evidence

The exhaustive claim — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/put_profile_outbound_request_batch.rs:8-13:

```
//! outbound requests only while it is `Running`, and any other state is the modelled
//! `ConflictException` (HTTP 409) naming the campaign and that state. Both are the rules
//! `PutOutboundRequestBatch` applies to a dial batch, and both are decided once on the
//! store (`dialable_campaign`) rather than in either handler, which words the refusal
//! too (`crate::state::DialRejected::message`), so the two report an absent campaign
//! alike; the two differ only in which buffer they write and in the per-request failure
//! catalog they report through.
```

Difference (1), which that sentence does not admit — src/ops/put_outbound_request_batch.rs:187-213 (no counterpart exists in the profile handler, whose `handle` body begins at put_profile_outbound_request_batch.rs:173 with `service_state`):

```
        if let Some(message) = input
            .outbound_requests
            .iter()
            .enumerate()
            .find_map(|(index, request)| {
                crate::state::channel_subtype_parameters_violation(
                    &format!(
                        "outboundRequests.{}.channelSubtypeParameters",
                        ::aws_smithy_schema_server::constraints::path::element(index + 1)
                    ),
                    &request.channel_subtype_parameters,
                )
            })
        {
            return Err(PutOutboundRequestBatchErrorModeled::ValidationException(
```

Difference (2) — src/ops/put_outbound_request_batch.rs:315-325:

```
            if !crate::state::dials_requested_channel(
                configured.as_ref(),
                &request.channel_subtype_parameters,
            ) {
                failed_requests.push(FailedRequest {
                    client_token: Some(request.client_token.clone()),
                    id: None,
                    failure_code: Some("InvalidInput".to_string()),
                });
                continue;
            }
```

Difference (3), documented by the sibling header — src/ops/put_outbound_request_batch.rs:15-17:

```
//! A refusal of the REQUEST's own values — a constraint the model declares on a member
//! of the batch — arrives nested in the `{ "message": … }` JSON document this
//! operation's refusal body is double-encoded in (`crate::service::validation`).
```

and keyed on that operation alone — src/service/validation.rs:87:

```
const DOUBLE_ENCODED_REFUSAL_OPERATION: &str = "PutOutboundRequestBatch";
```

The one home of the rule, which lists THREE per-operation items — src/state.rs:4081-4084 (doc of `dialable_campaign`, defined at :4089):

```
    /// names the state it judged so the caller's refusal can report it. What belongs to
    /// the CALLING operation is only which buffer it writes, the per-request failure
    /// catalog it reports through, and the mapping from a rejection to the error variant
    /// its model declares.
```

and the dial header's own two-item version, which drops the buffer — src/ops/put_outbound_request_batch.rs:9-13:

```
//! store's own decision (`dialable_campaign`), shared with
//! `PutProfileOutboundRequestBatch`, which words the refusal too
//! (`crate::state::DialRejected::message`), so the two report an absent campaign alike;
//! this handler keeps only the mapping to the error variants its model declares and its
//! own per-request failure catalog.
```

Test coverage that pins the CODE side, so the fix is doc-only: tests/all/outbound_batch_is_one_rule.rs:7-18 drives the SHARED gate through both operations (state refusal, served `Running` call, not-found sentence) and asserts nothing about the differences; tests/all/double_encoded_refusal_document.rs pins the nested envelope for `PutOutboundRequestBatch` alone; tests/all/instance_onboarding_tags_and_outbound_requests.rs:861-1023 and tests/all/profile_outbound_requests.rs:352-415 pin each operation's own per-request outcomes. Correcting the two header sentences changes no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/put_profile_outbound_request_batch.rs:12-13: "the two differ only in which buffer they write and in the per-request failure catalog they report through".
2. Read src/ops/put_outbound_request_batch.rs:187-213 and compare with src/ops/put_profile_outbound_request_batch.rs:173-184: the dial handler refuses the whole batch on `channel_subtype_parameters_violation` before resolving the campaign; the profile handler makes no such check, so a third per-operation difference exists.
3. Read src/ops/put_outbound_request_batch.rs:315-325: the dial handler fails a request whose channel the campaign is not configured for with `InvalidInput`; `grep -n 'dials_requested_channel' src/ops/*.rs` returns that call site only, so the per-request OUTCOME set differs and not merely the failure-code catalog.
4. Read src/ops/put_outbound_request_batch.rs:15-17 and src/service/validation.rs:87: only `PutOutboundRequestBatch`'s refusal body is double-encoded, a fourth difference the header's "only" excludes.
5. Read src/state.rs:4081-4084: the gate's own doc lists THREE per-operation items (buffer, per-request failure catalog, error-variant mapping), while put_profile_outbound_request_batch.rs:12-13 lists the first two and put_outbound_request_batch.rs:11-13 lists the last two — one rule stated three ways.
6. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 outbound_batch_is_one_rule double_encoded_refusal_document`: both pass against the code as it stands, confirming the handler headers are the drifted side and the correction is doc-only.
