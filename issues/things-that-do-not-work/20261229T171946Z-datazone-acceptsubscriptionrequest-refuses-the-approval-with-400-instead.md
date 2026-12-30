Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-subscription-approved-then-revoked
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.createdAt
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.createdBy
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.domainId
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.id
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.requestReason
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.status
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.subscribedListings
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.subscribedPrincipals
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.updatedAt
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 9f23a100e696b0d904df5f0475e63d8610038d5b

# datazone AcceptSubscriptionRequest refuses the approval with 400 instead of returning the ACCEPTED subscription-request envelope

> _Note: this issue was identified against the code base at commit `9f23a100e696b0d904df5f0475e63d8610038d5b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcceptSubscriptionRequest

## Description
1 net-new datazone wire cause. 1 cause.

Cause 1 of 1: AcceptSubscriptionRequest answers HTTP 400 for a subscription request the emulator itself created and already exposes through the subscription APIs, instead of answering 200 with the accepted request envelope. (fixture datazone-subscription-approved-then-revoked, step task#14)

  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) binds AcceptSubscriptionRequest to PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept with http code 200 and marks the operation @idempotent. Its output is AcceptSubscriptionRequestOutput, whose REQUIRED members are id (SubscriptionRequestId), createdBy (CreatedBy), domainId (DomainId), status (SubscriptionRequestStatus enum), createdAt / updatedAt (timestamps), requestReason (RequestReason, @length 1..4096, @sensitive), subscribedPrincipals (SubscribedPrincipals, @length 1..1) and subscribedListings (SubscribedListings, @length 1..1); updatedBy, reviewerId, decisionComment, existingSubscriptionId, metadataForms and defaultSubscribedLocation are optional. The modeled client errors for the operation are AccessDeniedException (403), ConflictException (409), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ThrottlingException (429), ValidationException (400) and UnauthorizedException (401) — so a 400 is reserved for a request that is actually malformed or violates an input constraint, and the state-machine refusal AWS reaches for when a request is not in an acceptable state is ConflictException (409), not ValidationException. The recording is the normative reference for this flow: against real DataZone the accept of this request succeeds with 200 and a body carrying status ACCEPTED plus the request's principals and listings, and the operation being @idempotent means re-issuing the accept for a request in its accepted state is answered the same way rather than refused. The concrete ids, domain id, asset/listing names, revisions and timestamps in the recording ('dzd_0my8ye24f00001', '0my8ye4hq0000a', 'inventory reporting', revision '2', the sim2real-probe-* names) are that run's generated values and are NOT part of the requirement — the requirement is the 200 status and the presence and types of the required members above, with values drawn from the request and the emulator's own state.

  Emulator: replay reports status: expected 200, got 400, and EVERY required success member missing from the body ($.id, $.domainId, $.status, $.createdAt, $.createdBy, $.updatedAt, $.requestReason, $.subscribedPrincipals, $.subscribedListings all 'missing ... got None'). The step is a mismatch, not a block: stub_path is empty, so the operation is implemented and is actively refusing the call. The refusal's error code and message are not carried in the replay detail, so no error wording is asserted here; what IS asserted is that no modeled refusal applies to this request at all — the preceding steps of the same fixture show the emulator happily serving this very subscription request and the subscription derived from it (CreateSubscriptionRequest at task#10 answers 201 and GetSubscription at task#12 answers 200 for the same domain), so a 400 ValidationException-class refusal at the accept is self-contradictory emulator state. Hypothesis: the accept handler applies a precondition (a status/decision guard, a missing-reviewer check, or a required-member check on the optional assetScopes / assetPermissions / decisionComment inputs) that the recorded request does not satisfy, and reports it as a 400 rather than either succeeding or, where a state guard genuinely applies, as the modeled 409 ConflictException.

  Why: AcceptSubscriptionRequest is the call that turns a pending subscription request into a grant, so a client driving the approve-then-revoke lifecycle cannot approve anything: the SDK raises a ValidationException-class error on a request that AWS approves, the subscription is never created, and every downstream call in the client's workflow (GetSubscription, RevokeSubscription, the grant on the subscription target) either 404s or operates on a request stuck in its pre-approval state. Because the failure is a 400 rather than a retryable class, SDK retry logic will not paper over it; the workflow simply terminates. It also masks the separately-filed body defect on this same step: the forms serialization issue 20261229T005323Z-datazone-acceptsubscriptionrequest-serializes-asset-listing-forms-as-a.md was written when this step still answered 200, and this cluster's divergence_key (status=200->400) is net-new — the replay reports owned_by [] for it, so no open issue carries this replay key and the fixer of that issue will not see this refusal.

  Fix: the AcceptSubscriptionRequest handler in the datazone service crate — specifically its request-admission/precondition path and the subscription-request state machine it consults, which must admit a request the emulator's own state holds in an acceptable state and let the handler build the 200 AcceptSubscriptionRequestOutput (status ACCEPTED, principals and listings projected from the stored request). Where a state guard legitimately rejects an accept, it belongs in the ConflictException (409) class the model binds to this operation, not in the 400 class. Note the related open issue 20261227T212404Z-datazone-subscription-responses-serialize-asset-listing-forms-as.md and the AcceptSubscriptionRequest forms issue above cover the SHAPE of the success body; neither covers the refusal, so both remain to be fixed after this one restores the 200.

  Traces: datazone-subscription-approved-then-revoked#task#14 (representative; cluster affected_count 1).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health answered 200 and the :36895 data listener accepts), 50 fixtures replayed, 818 steps total, 708 passed, 93 mismatched, 3 errored, 14 blocked, score 86.6%, 10 divergence clusters, bootstrap_signal false.

Cause 1 — AcceptSubscriptionRequest, fixture datazone-subscription-approved-then-revoked, step task#14 (verdict mismatch, affected_count 1, affected ['datazone-subscription-approved-then-revoked#task#14']):
  expected_status 200, actual_status 400
  detail: status: expected 200, got 400
    $.createdAt: missing (expected a CreatedAt timestamp — shape-asserted in the recording, got None)
    $.createdBy: missing (expected a CreatedBy value — shape-asserted, got None)
    $.domainId: missing (expected the request's own domain id, got None)
    $.id: missing (expected the accepted request's id, got None)
    $.requestReason: missing (expected the request reason sent on the create call, got None)
    $.status: missing (expected 'ACCEPTED', got None)
    $.subscribedListings: missing (expected a 1-element SubscribedListings projecting the subscribed asset listing, got None)
    $.subscribedPrincipals: missing (expected a 1-element SubscribedPrincipals naming the subscribing project, got None)
    $.updatedAt: missing (expected an UpdatedAt timestamp — shape-asserted, got None)
  divergence_key: service=datazone|AcceptSubscriptionRequest|status=200->400|keys=$.createdAt,$.createdBy,$.domainId,$.id,$.requestReason,$.status,$.subscribedListings,$.subscribedPrincipals,$.updatedAt,status
  owned_by: [] (no open issue carries this replay key)
  stub_path: "" (NOT blocked by an unimplemented operation — the handler exists and refuses)

The recorded concrete values in the expected body (domainId 'dzd_0my8ye24f00001', id '0my8ye4hq0000a', requestReason 'inventory reporting', listing id '0my8ye25v00009', entityId '0my8ye25o00008', ownerProjectId '0my8ye25400006', project id '0my8ye25a00007', name 'sim2real-probe-dz-item-c52c8378', entityType 'sim2real_probe_dz_kind_0b7fe633', revision '2') are that run's generated identifiers and names: they fill the envelope template from the request and the service's state and are not themselves requirements. The requirement is the 200 status and the required-member set with values drawn from the stored subscription request.

Context from the same fixture, showing the request and its subscription ARE present in emulator state at the time of the refusal: CreateSubscriptionRequest at datazone-subscription-approved-then-revoked#task#10 answered 201 and GetSubscription at datazone-subscription-approved-then-revoked#task#12 answered 200 (both diverge only on the already-owned asset-listing forms serialization, owned_by 20261227T212404Z-datazone-subscription-responses-serialize-asset-listing-forms-as.md).

Model evidence (smithy_query query=operation operation=AcceptSubscriptionRequest, model_path services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json): http {method PUT, uri /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, code 200}, idempotent true; required output members id, createdBy, domainId, status, createdAt, updatedAt, requestReason, subscribedPrincipals (length 1..1), subscribedListings (length 1..1); errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400, UnauthorizedException 401; the only required inputs are the two httpLabel members domainIdentifier and identifier (decisionComment, assetScopes and assetPermissions are all optional).

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and look at the AcceptSubscriptionRequest cluster with divergence_key service=datazone|AcceptSubscriptionRequest|status=200->400.
3. Manually: create a V2 DataZone domain (wait until AVAILABLE), create a producer project and a consumer project, create an asset with a metadata form attached, publish a listing for it, POST /v2/domains/{domainId}/subscription-requests naming that listing and the consumer project with a requestReason, then PUT /v2/domains/{domainId}/subscription-requests/{requestId}/accept with only the two path members (no decisionComment, no assetScopes, no assetPermissions).
4. Observed: HTTP 400 with none of the required AcceptSubscriptionRequestOutput members in the body. Expected: HTTP 200 with id, createdBy, domainId, status 'ACCEPTED', createdAt, updatedAt, requestReason, subscribedPrincipals (1 element) and subscribedListings (1 element), all drawn from the stored request. Repeat the same PUT a second time — the operation is @idempotent, so it must not start refusing on the second call either; and any genuine state refusal must be ConflictException (409), not a 400.
5. Re-replay datazone-subscription-approved-then-revoked#task#14 to confirm the cause is closed (note it will then surface the separately-filed forms-serialization defect on the 200 body).
