Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.rejected-subscription-request-update-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.rejected-subscription-request-update-rejected|run#17|AssertionError|assert message == expected, f"update of a rejected request said {message!r}"
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 2519082a768c685f361b5ff9c5b2e885e7dc84c4

# datazone: UpdateSubscriptionRequest on a REJECTED request is refused with emulator-authored wording instead of AWS's ConflictException message

> _Note: this issue was identified against the code base at commit `2519082a768c685f361b5ff9c5b2e885e7dc84c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSubscriptionRequest

## Description
1 net-new cause.

Cause 1 of 1: UpdateSubscriptionRequest correctly refuses an already-decided subscription request with ConflictException, but the message text is the emulator's own sentence rather than AWS's.
Failing check ids: datazone.rejected-subscription-request-update-rejected

AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models UpdateSubscriptionRequest (PATCH /v2/domains/{domainIdentifier}/subscription-requests/{identifier}) with ConflictException @httpError 409 among its errors; the model states only the error class, not its text, so the message itself is recorded behavior only. The recording shows AWS answering a revision of a request that is no longer PENDING with HTTP 409, error code ConflictException and the message "Unable to update SubscriptionRequest with status <STATUS>." — the fixed text is "Unable to update SubscriptionRequest with status " plus the trailing ".", and the only variable part is the request's current SubscriptionRequestStatus taken from the emulator's state (REJECTED in the replayed check; the same template applies to the other terminal statuses, e.g. APPROVED). The status is the only substituted value; no id, timestamp or request id appears in the message.

Emulator: the refusal carries the right code (ConflictException) but the message "Cannot update a subscription request with status REJECTED" — different fixed text ("Cannot update a subscription request with status" vs "Unable to update SubscriptionRequest with status"), the resource named in lowercase prose rather than by its modeled shape name SubscriptionRequest, and no terminating period.

Why: a client that branches on, logs, or asserts against the refusal text — the common pattern for distinguishing "already decided" from other 409s, since DataZone returns one ConflictException class for every conflict — sees a sentence that never occurs in AWS. Test suites and retry/alerting rules keyed on the documented sentence do not fire, and operators reading emulator logs see wording they cannot match to AWS runbooks.

Fix: the terminal-status guard in the UpdateSubscriptionRequest handler (services/service-com-amazonaws-datazone-datazone/src/ops/update_subscription_request.rs) must build the ConflictException message from AWS's template, interpolating the stored request's current status, rather than its own phrasing. The rest of the behavior the check exercises is already correct: the status stays REJECTED and the stored requestReason is left at the value set while the request was PENDING.

Traces: datazone.rejected-subscription-request-update-rejected (assertion: `update of a rejected request said 'Cannot update a subscription request with status REJECTED'`, expected `Unable to update SubscriptionRequest with status REJECTED.`).

## Evidence
Check datazone.rejected-subscription-request-update-rejected, [mismatch]:

  File "check_datazone_rejected_subscription_request_update_rejected.py", line 57, in run
    assert message == expected, f"update of a rejected request said {message!r}"
  AssertionError: update of a rejected request said 'Cannot update a subscription request with status REJECTED'

Expected (AWS, from the recording): error code ConflictException, HTTP 409, message "Unable to update SubscriptionRequest with status REJECTED."
Actual (emulator): error code ConflictException, message "Cannot update a subscription request with status REJECTED".

The error code assertion (`code == "ConflictException"`) passed; only the message diverges. The subsequent assertions the check makes about state (status still REJECTED, requestReason unchanged) were never reached.

## Steps to Reproduce
1. CreateDomain with an execution role and wait for status AVAILABLE.
2. CreateProject twice (a producer and a consumer project) in that domain.
3. CreateAssetType (empty formsInput), CreateAsset of that type in the producer project, then CreateListingChangeSet(entityType=ASSET, action=PUBLISH) and wait for the listing to be ACTIVE.
4. As an identity that is only a PROJECT_CONTRIBUTOR of the consumer project, CreateSubscriptionRequest for that listing; the request is PENDING.
5. UpdateSubscriptionRequest with a new requestReason — this succeeds while PENDING.
6. RejectSubscriptionRequest as the producer-side caller.
7. UpdateSubscriptionRequest again with any requestReason. The emulator answers ConflictException with "Cannot update a subscription request with status REJECTED"; AWS answers ConflictException 409 with "Unable to update SubscriptionRequest with status REJECTED."
