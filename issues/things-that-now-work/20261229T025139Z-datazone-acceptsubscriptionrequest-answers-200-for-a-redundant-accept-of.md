Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.subscription-request-double-accept-conflict-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.subscription-request-double-accept-conflict-rejected|_error_code_and_message#11|AssertionError|raise AssertionError("expected the call to be rejected, but it succeeded")
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 4af530aac95e74a467046df38b14b57bab4c77b0

# AcceptSubscriptionRequest answers 200 for a redundant accept of an already-resolved request instead of ValidationException

> _Note: this issue was identified against the code base at commit `4af530aac95e74a467046df38b14b57bab4c77b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcceptSubscriptionRequest

## Description
Cause 1 of 1: a redundant AcceptSubscriptionRequest on a subscription request that CreateSubscriptionRequest already resolved to ACCEPTED is accepted (HTTP 200) by the emulator, where DataZone refuses it with a 400 ValidationException. Failing check: datazone.subscription-request-double-accept-conflict-rejected.

AWS: Smithy (model services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) binds AcceptSubscriptionRequest to PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, success 200, and models ValidationException at HTTP 400 among its errors. The model does not state the state machine of a repeated decision, so for the rule itself this is recorded behavior only: when the subscribed listing has no SubscriptionTarget behind it, CreateSubscriptionRequest resolves the request to status ACCEPTED by itself and reports no existingSubscriptionId (no Subscription has materialized); an explicit AcceptSubscriptionRequest on that already-resolved request is then refused with HTTP 400, error code ValidationException and the message "The approved subscription is already revoked or unsubscribed." That message is entirely FIXED text for this error class — it echoes no identifier, status or timestamp from the request or from the store, so there is no variable part to fill. The refusal writes nothing: an independent GetSubscriptionRequestDetails afterwards still reports status ACCEPTED, the same updatedAt, and still no existingSubscriptionId.

Emulator: the call succeeds with 200 and the request record as it stands. The replay fails at check_datazone_subscription_request_double_accept_conflict_rejected.py line 45 -> _error_code_and_message line 97 with AssertionError: "expected the call to be rejected, but it succeeded" — i.e. no ClientError was raised at all. The positive controls just above it all passed, so the emulator did auto-resolve the create to ACCEPTED and did leave existingSubscriptionId absent; only the refusal is missing.

Why: a client that uses AcceptSubscriptionRequest as the decision step cannot tell, against this emulator, a decision it actually took from one that was never available to take. Code that branches on the ValidationException (to report "already decided / access no longer held" rather than "approved by you just now"), and tests that assert the double-accept is rejected, both take the success path and conclude a review happened. The whole negative class — accept of a resolved request — is unreachable, so the emulator is overly permissive on the decision state machine.

Fix: the disposition rule for this operation, in the DataZone state, plus the create path that seeds it. The emulator reports the request as it stands whenever the request is ACCEPTED *and* an APPROVED subscription for it is still held; CreateSubscriptionRequest, for a self-resolved (auto-ACCEPTED) ask, mints that APPROVED subscription at create time, so the "access is still held" branch is always taken and the refusal branch is never reached for an auto-resolved request. Either the self-resolved create must not materialize access that a decision was never taken for (Hypothesis: in AWS no Subscription exists for an auto-resolved request against a listing with no SubscriptionTarget, which is why the accept reports no access to report and refuses), or the disposition must refuse any accept of a request that no longer awaits a decision regardless of whether access is held. Whichever is chosen, an accept of an already-resolved request must be answered 400 ValidationException with the fixed message above and must write nothing.

Traces: see file/line citations below under evidence; failing check id in trace_ids.

## Evidence
Check: datazone.subscription-request-double-accept-conflict-rejected (verdict: mismatch).

Expected (AWS, as the recording shows): accept_subscription_request(domainIdentifier=<domain>, identifier=<request id of an ACCEPTED, auto-resolved request>) -> HTTP 400, Error.Code == "ValidationException", Error.Message == "The approved subscription is already revoked or unsubscribed." (message is wholly fixed text for this error class; no request or state values are interpolated). Afterwards GetSubscriptionRequestDetails still reports status ACCEPTED, an unchanged updatedAt, and no existingSubscriptionId.

Actual (emulator): HTTP 200 with the subscription-request record; no error raised.
  File "check_datazone_subscription_request_double_accept_conflict_rejected.py", line 45, in run
    code, message = _error_code_and_message(
  File "check_datazone_subscription_request_double_accept_conflict_rejected.py", line 97, in _error_code_and_message
    raise AssertionError("expected the call to be rejected, but it succeeded")
  AssertionError: expected the call to be rejected, but it succeeded

Code responsible:
- services/service-com-amazonaws-datazone-datazone/src/ops/accept_subscription_request.rs:314-329 — match accept_disposition(...) { ReportAsItStands => return Ok(answer(...)) , Refuse => ValidationException(SUBSCRIPTION_ALREADY_DECIDED_MESSAGE) }. The Refuse arm exists and already carries the correct message; it is simply not reached here.
- services/service-com-amazonaws-datazone-datazone/src/state/subscription_requests.rs:129-139 — accept_disposition returns ReportAsItStands when status == ACCEPTED && request_access_is_held(domain, &request.id).
- services/service-com-amazonaws-datazone-datazone/src/state/subscription_requests.rs:89-90 — SUBSCRIPTION_ALREADY_DECIDED_MESSAGE = "The approved subscription is already revoked or unsubscribed."
- services/service-com-amazonaws-datazone-datazone/src/ops/create_subscription_request.rs:376-377 and 430+ — a create whose status resolves to ACCEPTED mints a subscription id and records an APPROVED subscription, which makes request_access_is_held true for every auto-resolved request.
- services/service-com-amazonaws-datazone-datazone/src/state/subscriptions.rs:189-193 — request_access_is_held.

## Steps to Reproduce
1. Create a DataZone domain and wait for status AVAILABLE.
2. Create two projects in it: a producer and a consumer. (The same caller owns both, which is what makes the ask self-resolving.)
3. In the producer project, create a minimal asset type, create an asset of that type, and PUBLISH it with CreateListingChangeSet; poll GetListing until the listing is ACTIVE. Do NOT create a SubscriptionTarget for it.
4. CreateSubscriptionRequest(domainIdentifier=<domain>, subscribedPrincipals=[{project:{identifier:<consumer>}}], subscribedListings=[{identifier:<listing>}], requestReason="..."). Observe status == "ACCEPTED" and no existingSubscriptionId (both hold on the emulator).
5. GetSubscriptionRequestDetails on the returned id; note status ACCEPTED and updatedAt.
6. Call AcceptSubscriptionRequest(domainIdentifier=<domain>, identifier=<request id>).
   Expected: HTTP 400 ValidationException "The approved subscription is already revoked or unsubscribed."
   Actual: HTTP 200 with the request record.
7. GetSubscriptionRequestDetails again and confirm status, updatedAt and the absence of existingSubscriptionId are unchanged (the refusal must be write-free).
