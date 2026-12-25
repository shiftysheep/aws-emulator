Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__pricing-plan-manager__wafv2.stale-etag-cancel-rejected-subscription-stays-active
Issue-Key: cloudfront__pricing-plan-manager__wafv2.stale-etag-cancel-rejected-subscription-stays-active|run#10|AssertionError|assert code == "ValidationException", f"expected ValidationException, got {code}: {message!r}"
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.pricingplanmanager#AWSPricingPlanManager com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 0de8130f34529087f9ee2178e063b2b8dcbce97b

# CancelSubscription with a stale If-Match is refused ConflictException (409) instead of ValidationException (400), with emulator-authored wording

> _Note: this issue was identified against the code base at commit `0de8130f34529087f9ee2178e063b2b8dcbce97b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelSubscription

## Description
REOPENS 20261208T123625Z-cloudfront-pricing-plan-manager-wafv2-cancelsubscription-with-a-stale-if-match-is-refused.md: its fix left the call refused. The same check fails again on the same call, still refused with the wrong error class — only the message text has changed since that issue was closed.

Cause 1 of 1: the stale-ETag precondition refusal of pricing-plan-manager CancelSubscription uses the wrong error class and non-AWS wording. Failing check: cloudfront__pricing-plan-manager__wafv2.stale-etag-cancel-rejected-subscription-stays-active.

AWS: Smithy (com.amazonaws.pricingplanmanager, model services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/smithy-model/com-amazonaws-pricingplanmanager-awspricingplanmanager.json) models CancelSubscription with a @required `ifMatch` bound to the If-Match header (POST /v1/CancelSubscription) and declares BOTH ValidationException (httpError 400) and ConflictException (httpError 409) among its errors, so the model alone does not pick between them for an ETag mismatch. The recording resolves it: an If-Match value that is not the subscription's current ETag is refused as ValidationException, HTTP 400, with the message `Invalid or outdated ETag '<ifMatch>': retrieve current ETag and retry.` Fixed text: "Invalid or outdated ETag '" and "': retrieve current ETag and retry."; the single variable part is the rejected If-Match value, taken verbatim from the request (the `<etag>-stale` value a given run sends fills that slot — it is not part of the template). The refusal is side-effect free: GetSubscription still reports status ACTIVE, carries no scheduledChange, and returns the same eTag, and CancelSubscription with that current eTag then cancels normally.

Emulator: the same call is refused as ConflictException (HTTP 409, the model's httpError for that shape) with the message "The ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry." — wording the model carries only as ConflictException's *documentation prose*, not as AWS's wire message for this trigger, and which no longer even echoes the rejected If-Match value. The check stops at `assert code == "ValidationException"` with `AssertionError: expected ValidationException, got ConflictException: 'The ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry.'`, so the downstream assertions (status stays ACTIVE, no scheduledChange, eTag unchanged, current-ETag cancel succeeds) were not graded in this run.

Note: the open static issue 20261217T140812Z-pricing-plan-manager-updatesubscription-error-response.md argues the opposite mapping (409 ConflictException for every ifMatch mutator) from the ConflictException doc string alone; the recorded AWS behavior for CancelSubscription contradicts it, and that issue does not cover this behavioral divergence. Whichever way the shared mapping is stated, CancelSubscription's recorded refusal is 400 ValidationException with AWS's wording.

Why: ValidationException and ConflictException are distinct classes to every SDK. A client that branches on ValidationException to re-read the subscription and retry the cancel with a fresh ETag never takes that branch against the emulator; retry middleware keyed on ConflictException as a transient/retryable conflict will loop or surface the wrong failure; and the dropped If-Match value removes the only part of the message a caller can use to tell which stale tag was rejected.

Fix: the CancelSubscription handler's If-Match/ETag precondition path in the pricing-plan-manager crate — the ETag-mismatch arm of the shared precondition-failure mapping used by that handler must produce ValidationException (400) with AWS's message template including the rejected If-Match value, with ConflictException reserved for an actual conflicting subscription state (e.g. a pending scheduled change). Sibling ifMatch mutators share that mapping, so the change belongs where the mismatch arm is classified, not in a per-handler patch.

Traces: cloudfront__pricing-plan-manager__wafv2.stale-etag-cancel-rejected-subscription-stays-active (an ACTIVE FREE CloudFront-family subscription cancelled with its current ETag plus a suffix).

## Evidence
Expected (AWS, recorded): CancelSubscription(arn=<subscription arn>, ifMatch=<not the current ETag>) -> HTTP 400, Error.Code "ValidationException", Error.Message "Invalid or outdated ETag '<the rejected ifMatch value>': retrieve current ETag and retry."; the subscription is unchanged (GetSubscription: status ACTIVE, no scheduledChange, same eTag), and the current ETag then cancels it.

Actual (emulator): Error.Code "ConflictException" (HTTP 409), Error.Message "The ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry." — no If-Match value interpolated.

Check output:
  File "check_cloudfront__pricing_plan_manager__wafv2_stale_etag_cancel_rejected_subscription_stays_active.py", line 266, in run
    assert code == "ValidationException", f"expected ValidationException, got {code}: {message!r}"
  AssertionError: expected ValidationException, got ConflictException: 'The ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry.'

Model: CancelSubscription errors = AccessDeniedException(403), ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400); input ifMatch is @required and httpHeader "If-Match".

Prior fixed issue covering exactly this call and assertion: 20261208T123625Z-cloudfront-pricing-plan-manager-wafv2-cancelsubscription-with-a-stale-if-match-is-refused.md (also 20261208T164259Z-pricing-plan-manager-stale-if-match-on-cancelsubscription-returns-conflictexception-409.md). The call is still refused with ConflictException.

## Steps to Reproduce
1. CreateDistribution (Enabled=false, one custom origin with OriginProtocolPolicy=https-only, DefaultCacheBehavior using the AWS managed Managed-CachingDisabled cache policy) and poll GetDistribution until Status=Deployed.
2. wafv2 in us-east-1: CreateWebAcl(Scope="CLOUDFRONT", DefaultAction={Allow:{}}). Attach its ARN to the distribution via GetDistributionConfig + UpdateDistribution(WebACLId=<arn>, IfMatch=<etag>) and poll to Deployed again.
3. pricing-plan-manager (us-east-1): CreateSubscription(planFamily="CloudFront", planTier="FREE", resourceArns=[<distribution arn>, <web ACL arn>]); poll GetSubscription until status=="ACTIVE" and note its eTag E.
4. Call CancelSubscription(arn=<subscription arn>, ifMatch=E + "-stale").
5. Observe the refusal. AWS: HTTP 400, Error.Code "ValidationException", Error.Message "Invalid or outdated ETag '<E>-stale': retrieve current ETag and retry.". Emulator: HTTP 409, Error.Code "ConflictException", Error.Message "The ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry.".
6. Then GetSubscription must still report status ACTIVE, no scheduledChange and eTag E, and CancelSubscription(arn, ifMatch=E) must succeed and the subscription must disappear (GetSubscription -> ResourceNotFoundException).
