Issue-Severity: HIGH
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: a082bbec86a9157f41a3e9da4c8126ca9666aa89

# An If-Match that is not the subscription's current ETag answers 400 ValidationException instead of the modelled 409 ConflictException

_Filed: 2026-12-25T05:34:54Z_
_Operation: ApprovePaidSubscription | Class: error-response_

> _Note: this issue was identified against the code base at commit `a082bbec86a9157f41a3e9da4c8126ca9666aa89`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model names the If-Match/ETag mismatch as the condition `ConflictException` (HTTP 409) reports. The crate's one shared precondition mapping answers it with `ValidationException` (HTTP 400) instead, and every mutating operation of this service reaches that mapping: ApprovePaidSubscription, CancelSubscription, CancelSubscriptionChange, UpdateSubscription, AssociateResourcesToSubscription and DisassociateResourcesFromSubscription. A client that branches on the error code to decide "re-read the subscription and retry" (the remedy the model's own sentence states) never sees the 409 the model documents for that case, and sees 400 — the code the same service also uses for business-rule failures the caller must fix in the body — instead.

The defect is one line in the shared mapping (`PreconditionFailure::into_operation_error`), which is why one issue covers all six handlers: each handler only names its own two error constructors and hands the choice to the mapping. `ApprovePaidSubscription` is the first operation on the checklist whose handler calls it.

Note that the crate marks every refusal it took from a recording explicitly ("Recorded behaviour" appears on `client_token_parameters_differ`, `invalid_resource_arn` and `resource_named_more_than_once`); `etag_mismatch` carries no such marker — it is argued from the shapes, and the argument omits the model sentence that decides it.

## Evidence

MODEL (smithy_query query="shape", shape="ConflictException"): "The request conflicts with the current state of the resource. This typically occurs when the <code>ETag</code> value in the <code>If-Match</code> header does not match the current version of the subscription. Retrieve the latest version and retry." — `errorKind: client`, `httpError: 409`. The same sentence is reproduced in the crate's own generated contract header, e.g. services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/ops/approve_paid_subscription.rs (ApprovePaidSubscription's `ConflictException` entry) and src/ops/update_subscription.rs:78-80: "//! * `ConflictException` (HTTP 409) — The request conflicts with the current state of the resource. This typically occurs when the ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry."

CODE — the shared mapping sends that exact condition to the 400 class, services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state.rs:602-605:
```
        match self {
            Self::NotFound => not_found(subscription_not_found(arn)),
            Self::ETagMismatch { rejected } => validation(etag_mismatch(arn, &rejected)),
        }
```
and src/state.rs:699-704:
```
pub fn etag_mismatch(arn: &str, rejected: &str) -> ValidationException {
    ValidationException {
        message: format!("Invalid or outdated ETag '{rejected}': retrieve current ETag and retry."),
```
The mismatch itself is detected in src/state.rs:879-883: `if record.etag() != if_match { return Err(PreconditionFailure::ETagMismatch { rejected: if_match.to_string() }); }`.

CALLER — src/ops/approve_paid_subscription.rs:221-229:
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
The identical five lines appear in src/ops/cancel_subscription.rs:225-233, src/ops/cancel_subscription_change.rs:221-229, src/ops/update_subscription.rs:233-241, src/ops/disassociate_resources_from_subscription.rs:258-266 and src/ops/associate_resources_to_subscription.rs:438-446.

TEST COVERAGE — the 400 is pinned for all six mutators in tests/all/precondition_failure_is_one_mapping.rs:208-241 (`a_tag_the_service_did_not_issue_is_the_validation_class_for_every_mutator`, asserting `refused.status, 400` and `Some("ValidationException")`), and the stated reason is tests/all/a_lost_version_is_the_validation_class.rs:7-17: "An `If-Match` value that is not the subscription's current entity tag is a VALUE the caller has to correct in its own request … so it is HTTP 400 `ValidationException` … HTTP 409 `ConflictException` is left for a conflicting STATE of the subscription itself". That reason quotes only the FIRST sentence of the ConflictException doc ("The request conflicts with the current state of the resource") and omits the second one, which names the If-Match mismatch as the trigger. An earlier suite pinned the opposite and was retired: tests/all/a_lost_version_is_the_conflict_class.rs:3-6 — "Superseded by `a_lost_version_is_the_validation_class` … the conflict class is left for a conflicting state of the subscription itself."

## Steps to Reproduce

1. CreateSubscription with planFamily=CloudFront, planTier=BUSINESS, approvalMode=MANUAL and a valid distribution + web ACL; note the returned `ETag` header (e.g. "1") and the subscription `arn`.
2. POST /v1/ApprovePaidSubscription with that `arn` and header `If-Match: 9999` (a tag this service never issued for the record).
3. Observe HTTP 400 with `__type` ValidationException and message `Invalid or outdated ETag '9999': retrieve current ETag and retry.`
4. Expected per the model's ConflictException documentation ("This typically occurs when the ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry.", httpError 409): HTTP 409 ConflictException.
5. Repeat against CancelSubscription, CancelSubscriptionChange, UpdateSubscription, AssociateResourcesToSubscription and DisassociateResourcesFromSubscription — all six answer 400 through the same mapping in src/state.rs:602-605.
