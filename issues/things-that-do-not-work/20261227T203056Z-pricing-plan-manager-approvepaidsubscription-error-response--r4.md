Issue-Severity: HIGH
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 69d7d1ac536d36175373f1ab100f592e60499eda

# Answer a stale If-Match with ConflictException (409), the class the model names for that trigger

_Filed: 2026-12-27T20:30:56Z_
_Operation: ApprovePaidSubscription | Class: error-response_

> _Note: this issue was identified against the code base at commit `69d7d1ac536d36175373f1ab100f592e60499eda`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every mutating operation of this service resolves its subscription through the one shared helper `ComAmazonawsPricingplanmanagerAwspricingplanmanagerState::resolve_for_mutation`, and when the caller's `If-Match` is not the record's current entity tag the refusal is mapped to the operation's `ValidationException` (HTTP 400) by `PreconditionFailure::into_operation_error`.

The Smithy model names that exact trigger for the OTHER modelled class: `ConflictException` (HTTP 409) is documented as "This typically occurs when the `ETag` value in the `If-Match` header does not match the current version of the subscription. Retrieve the latest version and retry." The model declares `ConflictException` on every one of the six `ifMatch`-bearing operations (ApprovePaidSubscription, AssociateResourcesToSubscription, CancelSubscription, CancelSubscriptionChange, DisassociateResourcesFromSubscription, UpdateSubscription), so the class is available on each of them, and the emulator never uses it for the trigger the model names it for — it reserves 409 only for "a change already pending on the record", a trigger the model's ConflictException doc does not mention at all.

`ValidationException`, by contrast, is documented for other triggers entirely: "The request failed a business rule validation. For example, the specified resource might already be associated with another subscription, or the subscription might not be in the required state for this operation." Nothing in that sentence covers an `If-Match` header mismatch.

The practical consequence is that a client doing optimistic concurrency — the whole point of the `ETag`/`If-Match` pair, which `ifMatch` documents as "The `ETag` value from a previous `GetSubscription` or `ListSubscriptions` response" — branches on the error code/status to decide whether to re-read and retry. This emulator hands it a 400 `ValidationException`, the class a client treats as a non-retryable request defect, for the one condition the model says is the retry-after-re-read case.

The fix is in one place: make `PreconditionFailure::ETagMismatch` map to each operation's `ConflictException` constructor (`etag_mismatch` already carries the subscription in `resourceId`, which `ConflictException` declares `@required`), which changes every one of the six operations at once because they all already name only their own two constructors.

## Evidence

SMITHY (the sentence states the trigger itself):
`smithy_query(query="doc", shape="ConflictException")` ->
  "The request conflicts with the current state of the resource. This typically occurs when the <code>ETag</code> value in the <code>If-Match</code> header does not match the current version of the subscription. Retrieve the latest version and retry."  (httpError 409)
`smithy_query(query="doc", shape="ValidationException")` ->
  "The request failed a business rule validation. For example, the specified resource might already be associated with another subscription, or the subscription might not be in the required state for this operation."  (httpError 400 — no mention of If-Match)
ConflictException is declared on all six ifMatch-bearing operations: `services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/OPERATIONS.md:30,37,44,51,65,88` — e.g. line 30: "- **Errors:** `AccessDeniedException (HTTP 403)`, `ConflictException (HTTP 409)`, ...".

CODE (does the opposite):
`src/state.rs:880-884`
```
        if record.etag() != if_match {
            return Err(PreconditionFailure::ETagMismatch {
                rejected: if_match.to_string(),
            });
        }
```
`src/state.rs:602-605`
```
        match self {
            Self::NotFound => not_found(subscription_not_found(arn)),
            Self::ETagMismatch { rejected } => validation(etag_mismatch(arn, &rejected)),
        }
```
`src/state.rs:700-705`
```
pub fn etag_mismatch(arn: &str, rejected: &str) -> ValidationException {
    ValidationException {
        message: format!("Invalid or outdated ETag '{rejected}': retrieve current ETag and retry."),
        resource_id: Some(arn.to_string()),
    }
}
```
Call site (first checklist operation to reach it): `src/ops/approve_paid_subscription.rs:221-229`
```
        let record = store
            .resolve_for_mutation(&arn, &if_match)
            .map_err(|failure| {
                failure.into_operation_error(
                    &arn,
                    ApprovePaidSubscriptionErrorModeled::ResourceNotFoundException,
                    ApprovePaidSubscriptionErrorModeled::ValidationException,
                )
            })?;
```
the same two-constructor call appears in `cancel_subscription.rs:225-233`, `cancel_subscription_change.rs:221-229`, `update_subscription.rs:233-241`, `associate_resources_to_subscription.rs:438-446` and `disassociate_resources_from_subscription.rs:258-266`.

WHY THE CRATE'S OWN JUSTIFICATION DOES NOT HOLD (kind A contradicts the stated reason):
`src/state.rs:691-696` argues "An `If-Match` that is not the record's current entity tag is a VALUE the caller has to correct in its own request ... so it is the modelled `ValidationException` (HTTP 400) ... The modelled `ConflictException` (HTTP 409) is left for a conflicting state of the subscription itself".
`tests/all/precondition_failure_is_one_mapping.rs:13-17` states the same reason and cites only `smithy_query(query="shape", shape="ValidationException")` — the doc that names other triggers.
`tests/all/stale_if_match_is_a_validation_failure.rs:12-17` states: "`ConflictException` (HTTP 409) is not that refusal: the model declares both classes on all six `ifMatch`-bearing operations and picks between them for neither trigger" — but the model DOES pick: the ConflictException doc names the If-Match mismatch verbatim.
`tests/all/a_lost_version_is_the_validation_class.rs:12-15` quotes only the FIRST sentence of that doc ("The request conflicts with the current state of the resource") and omits the next sentence, which is the one that names the trigger.

TEST COVERAGE that pins the current (wrong) class, and would need updating with the fix:
`tests/all/stale_if_match_is_a_validation_failure.rs:85-91`
```
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some("ValidationException")),
```
`tests/all/precondition_failure_is_one_mapping.rs:112-114` (`etag_mismatch_message`), `tests/all/a_lost_version_is_the_validation_class.rs`, and the already-retired `tests/all/a_lost_version_is_the_conflict_class.rs:3-7` ("Superseded by `a_lost_version_is_the_validation_class`"), which shows the 409 behaviour was deliberately replaced by the 400 one.

## Steps to Reproduce

1. POST /v1/CreateSubscription {"planFamily":"CloudFront","planTier":"BUSINESS","resourceArns":[<one distribution>,<one web ACL>],"approvalMode":"MANUAL"} and note the subscription `arn` and the `ETag` response header (e.g. "1").
2. POST /v1/ApprovePaidSubscription {"arn":"<arn>"} with header `If-Match: 999` (any value that is not the record's current tag).
3. Expected per the model: HTTP 409 `ConflictException` — "This typically occurs when the ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry." (smithy_query(query="doc", shape="ConflictException")).
4. Actual: HTTP 400 `ValidationException` with "Invalid or outdated ETag '999': retrieve current ETag and retry." (src/state.rs:700-705 reached from src/state.rs:604).
5. Repeat against CancelSubscription, CancelSubscriptionChange, UpdateSubscription, AssociateResourcesToSubscription and DisassociateResourcesFromSubscription with a stale If-Match — all six answer 400 ValidationException through the same shared mapping.
