Issue-Source: trace-sweep-divergence
Issue-Trace: pricing-plan-manager-free-subscription-token-replay-and-etag-rules
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pricing-plan-manager-free-subscription-token-replay-and-etag-rules
Issue-Shape-Id: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Key: pricing-plan-manager|CancelSubscription|4xx->4xx|$.message
Issue-Key: pricing-plan-manager|CancelSubscription|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: pricing-plan-manager|CancelSubscription|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Trace-Services: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 968588ffe0e3031cc54e1faf262663f315bdc1c9

# CancelSubscription stale If-Match answered ConflictException 409 instead of ValidationException 400

> _Note: this issue was identified against the code base at commit `968588ffe0e3031cc54e1faf262663f315bdc1c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelSubscription

## Description
Cause 1 of 1: the ETag-mismatch arm of pricing-plan-manager's If-Match precondition check classifies a stale/unknown If-Match on CancelSubscription as ConflictException (HTTP 409) with documentation prose as its message, where AWS refuses it as ValidationException (HTTP 400) with its own message template. Fixture pricing-plan-manager-free-subscription-token-replay-and-etag-rules, step task#12.

AWS: Smithy (com.amazonaws.pricingplanmanager#AWSPricingPlanManager, services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/smithy-model/com-amazonaws-pricingplanmanager-awspricingplanmanager.json) models CancelSubscription as POST /v1/CancelSubscription with a @required `ifMatch` bound to the If-Match header, and declares BOTH ValidationException (httpError 400) and ConflictException (httpError 409) among its errors, so the model alone does not choose between them for an ETag mismatch. The recording resolves it: an If-Match value that is not the subscription's current ETag is refused with HTTP 400, error code `ValidationException`, message `Invalid or outdated ETag '<ifMatch>': retrieve current ETag and retry.` Fixed text: "Invalid or outdated ETag '" and "': retrieve current ETag and retry."; the single variable part is the rejected If-Match value, taken verbatim from the request (the `sim2real-stale-etag` value this particular recording sends merely fills that slot and is not part of the template).

Emulator: the same call is answered HTTP 409 with x-amzn-errortype `ConflictException` and message "The ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry." — wording the model carries only as ConflictException's documentation prose, not as AWS's wire message for this trigger, and which no longer interpolates the rejected If-Match value at all.

Why: ValidationException and ConflictException are distinct classes to every SDK and to retry middleware. A client that branches on ValidationException to re-read the subscription and retry the cancel with a fresh ETag never takes that branch against the emulator; middleware that treats a 409 conflict as transient/retryable will loop or surface the wrong failure; and because the emulator's message drops the rejected If-Match value, a caller cannot tell which stale tag was refused.

Fix: the pricing-plan-manager crate's shared If-Match/ETag precondition mapping used by CancelSubscription's handler — the ETag-mismatch arm must map to ValidationException (400) with AWS's message template including the rejected If-Match value, with ConflictException (409) reserved for an actual conflicting subscription state (e.g. a pending scheduled change). The mapping is shared by the other ifMatch-bearing mutators, so the change belongs where the mismatch arm is classified rather than in a per-handler patch.

Related open issues (neither covers this wire step): 20261220T014158Z-cloudfront-pricing-plan-manager-wafv2-cancelsubscription-with-a-stale-if-match-is-refused--r2.md reports the same refusal from the behavioral suite but carries no replay key for this fixture step; 20261217T140812Z-pricing-plan-manager-updatesubscription-error-response.md argues the opposite mapping (409 ConflictException for every ifMatch mutator) from ConflictException's doc string alone, and the recorded AWS behavior for CancelSubscription contradicts it.

Traces: pricing-plan-manager-free-subscription-token-replay-and-etag-rules#task#12.

## Evidence
Replay divergence (verdict mismatch, divergence_key service=pricing-plan-manager|CancelSubscription|status=400->409|keys=$.message,$headers.x-amzn-errortype,status):
- status: expected 400, got 409
- $.message: expected "Invalid or outdated ETag 'sim2real-stale-etag': retrieve current ETag and retry.", got "The ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry."
- $headers.x-amzn-errortype: got 'ConflictException' (expected a ValidationException-shaped refusal)

Expected (AWS, recorded): CancelSubscription(arn=<subscription arn>, ifMatch=<not the current ETag>) -> HTTP 400, error code ValidationException, message "Invalid or outdated ETag '<the rejected ifMatch value>': retrieve current ETag and retry."
Actual (emulator): HTTP 409, x-amzn-errortype ConflictException, message "The ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry."

Model: CancelSubscription errors = AccessDeniedException(403), ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400); input `ifMatch` is @required and httpHeader "If-Match"; http = POST /v1/CancelSubscription.

## Steps to Reproduce
1. Replay fixture pricing-plan-manager-free-subscription-token-replay-and-etag-rules against the emulator and stop at step task#12.
2. Equivalently, by hand: POST /v1/CreateSubscription for a FREE CloudFront-family subscription and poll GetSubscription until status == ACTIVE, noting its eTag E.
3. POST /v1/CancelSubscription with {"arn":"<subscription arn>"} and header If-Match: <any value that is not E> (the fixture sends "sim2real-stale-etag").
4. Observe the emulator answer HTTP 409 with x-amzn-errortype ConflictException and message "The ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry.".
5. Expected per the recording: HTTP 400, error code ValidationException, message "Invalid or outdated ETag '<the rejected If-Match value>': retrieve current ETag and retry." The refusal must stay side-effect free: GetSubscription still reports ACTIVE with eTag E, and CancelSubscription with If-Match: E then succeeds.
