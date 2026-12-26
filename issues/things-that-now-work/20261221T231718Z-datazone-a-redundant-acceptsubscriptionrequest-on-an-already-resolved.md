Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.subscription-request-double-accept-conflict-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.subscription-request-double-accept-conflict-rejected|_error_code_and_message#11|AssertionError|raise AssertionError("expected the call to be rejected, but it succeeded")
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 51071c5486b60f52a18b3e809d6bc841174187d8

# datazone: a redundant AcceptSubscriptionRequest on an already-resolved (ACCEPTED) subscription request succeeds instead of being refused ValidationException

> _Note: this issue was identified against the code base at commit `51071c5486b60f52a18b3e809d6bc841174187d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcceptSubscriptionRequest

## Description
1 net-new cause, on service datazone.

Cause 1 of 1: AcceptSubscriptionRequest is admitted on a subscription request whose status is already ACCEPTED, instead of being refused.

  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models AcceptSubscriptionRequest as PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, @idempotent, success HTTP 200, with the errors AccessDeniedException (403), ConflictException (409), InternalServerException (500), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ThrottlingException (429), ValidationException (@httpError 400) and UnauthorizedException (401); its output requires `status` -> SubscriptionRequestStatus and `updatedAt` -> UpdatedAt. The model fixes the error classes only, so the specific refusal is recorded behavior only: when the named request is no longer in a decidable state, AWS refuses the accept with HTTP 400, error code ValidationException and the message "The approved subscription is already revoked or unsubscribed." — that sentence is entirely FIXED text for this error class; it interpolates no name, id, status, timestamp or request id from the request or from state. AWS also leaves the request unmutated by the refused call: a following GetSubscriptionRequestDetails still reports status ACCEPTED, the same `updatedAt` as before the refused accept, and still no `existingSubscriptionId` (a listing with no SubscriptionTarget materializes no Subscription).

  Emulator: the same AcceptSubscriptionRequest returns 2xx — it raises no error at all. The replayed check reaches `_error_code_and_message` and fails with AssertionError: "expected the call to be rejected, but it succeeded", i.e. the handler has no terminal/already-resolved-status guard and re-decides a request that CreateSubscriptionRequest had already auto-resolved to ACCEPTED (auto-resolution happens because the subscribed listing carries no SubscriptionTarget). Because the call is admitted, it is also free to re-stamp `updatedAt` and/or mint a Subscription (`existingSubscriptionId`) that AWS never creates for a no-target listing; the check never gets to those effect-absent assertions, so only the admitted call itself is directly observed.

  Why: DataZone clients treat the accept of an already-decided request as a guarded, failing operation — approval workflows, retry loops and reconciliation jobs rely on the second accept being refused so that a double submission is detected rather than silently applied. On the emulator every redundant accept reports success, so a client cannot distinguish "I decided it" from "it was already decided", loses the ValidationException branch it codes for, and may observe a bumped updatedAt or a materialized subscription id for a listing that has no SubscriptionTarget. Code that asserts the refusal passes against the emulator and breaks against AWS.

  Fix: the AcceptSubscriptionRequest handler's validation in services/service-com-amazonaws-datazone-datazone (src/ops/accept_subscription_request.rs) must, before mutating anything, load the stored subscription request and refuse when its SubscriptionRequestStatus is not a decidable (PENDING) one — returning HTTP 400 ValidationException with AWS's fixed sentence "The approved subscription is already revoked or unsubscribed." — and must leave the stored request untouched (status, updatedAt, and the absence of existingSubscriptionId all unchanged) on that path.

  Traces: datazone.subscription-request-double-accept-conflict-rejected.

Open issues that do NOT cover this cause (the replay reports this check with no owner and no stub path): 20261220T084924Z-datazone-updatesubscriptionrequest-on-a-rejected-request-is-refused.md concerns UpdateSubscriptionRequest on a REJECTED request (wrong wording on a refusal that IS made), not AcceptSubscriptionRequest being admitted; 20261220T102850Z-datazone-subscription-reads-and-conflict-refusal-diverge-from.md covers UpdateSubscriptionRequest ConflictException wording and the subscription-read `forms` projection; 20261216T214714Z-datazone-4-net-new-causes-startmetadatagenerationrun-refuses-with.md and 20261215T073144Z-datazone-subscription-request-responses-project-the-asset-s.md cover other operations. None of them carries this check or the accept-path guard.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 81/121 passed; this check is reported under '### datazone' as [mismatch] datazone.subscription-request-double-accept-conflict-rejected with an empty owner and no stub path.

Failure detail from the replay:
  File "check_datazone_subscription_request_double_accept_conflict_rejected.py", line 45, in run
    code, message = _error_code_and_message(
  File "check_datazone_subscription_request_double_accept_conflict_rejected.py", line 97, in _error_code_and_message
    raise AssertionError("expected the call to be rejected, but it succeeded")
  AssertionError: expected the call to be rejected, but it succeeded

Positive control inside the same check passed, so the credentials/account are healthy for datazone and this is not a blanket-denial or blanket-admission artifact: CreateSubscriptionRequest returned status == "ACCEPTED" for a listing with no SubscriptionTarget, and an independent GetSubscriptionRequestDetails confirmed status ACCEPTED with no existingSubscriptionId.

Expected (AWS):   PUT /v2/domains/{domainId}/subscription-requests/{id}/accept -> HTTP 400, Error.Code "ValidationException", Error.Message "The approved subscription is already revoked or unsubscribed." (the whole sentence is fixed text for this error class; no variable part). The request is then unmutated: status still ACCEPTED, updatedAt identical to the pre-call read, existingSubscriptionId still absent.
Actual (emulator): the same call returns a 2xx success response with no error.

The request id, the generated domain/project/asset/listing/request ids and the timestamps in the recording are per-run values and are not part of the requirement; the status code, the error code and the fixed message sentence are.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the behavioral suite (simparity-behavioral-aws-v1) and observe check datazone.subscription-request-double-accept-conflict-rejected under service datazone.
3. Manually: create a DataZone domain (with an IAM domain-execution role) and wait for status AVAILABLE; create a producer project and a consumer project; create a minimal asset type and asset in the producer project and PUBLISH it via CreateListingChangeSet, polling GetListing until status ACTIVE.
4. Call CreateSubscriptionRequest with subscribedPrincipals=[{project:{identifier:<consumer project id>}}] and subscribedListings=[{identifier:<listing id>}]. Because the listing has no SubscriptionTarget the request auto-resolves: the response status is ACCEPTED, and GetSubscriptionRequestDetails confirms ACCEPTED with no existingSubscriptionId.
5. Call AcceptSubscriptionRequest(domainIdentifier=<domain id>, identifier=<request id>). The emulator returns 2xx success; AWS refuses with HTTP 400 ValidationException "The approved subscription is already revoked or unsubscribed.".
6. Call GetSubscriptionRequestDetails again: on AWS status is still ACCEPTED, updatedAt is unchanged from step 4's read, and existingSubscriptionId is still absent.
7. Re-replay datazone.subscription-request-double-accept-conflict-rejected to confirm the fix.
