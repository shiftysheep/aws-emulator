Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-subscription-approved-then-revoked
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-subscription-approved-then-revoked datazone-update-designation-edits-user-created-designation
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
Issue-Key: datazone|CreateDesignation|2xx->4xx|$.createdAt
Issue-Key: datazone|CreateDesignation|2xx->4xx|$.createdBy
Issue-Key: datazone|CreateDesignation|2xx->4xx|$.deletionProtection
Issue-Key: datazone|CreateDesignation|2xx->4xx|$.description
Issue-Key: datazone|CreateDesignation|2xx->4xx|$.designationType
Issue-Key: datazone|CreateDesignation|2xx->4xx|$.domainId
Issue-Key: datazone|CreateDesignation|2xx->4xx|$.id
Issue-Key: datazone|CreateDesignation|2xx->4xx|$.lastUpdatedAt
Issue-Key: datazone|CreateDesignation|2xx->4xx|$.name
Issue-Key: datazone|CreateDesignation|2xx->4xx|$.policy
Issue-Key: datazone|CreateDesignation|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 533241018915f7e7083f5ce86727a894ce974499

# datazone: over-strict validation refuses two requests AWS accepts — an accept of an ask-resolved subscription request and a designation policy naming a permission-group action

> _Note: this issue was identified against the code base at commit `533241018915f7e7083f5ce86727a894ce974499`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcceptSubscriptionRequest

## Description
Two net-new datazone wire divergences that share one fault: a guard the emulator applies is STRICTER than the service's, so a request AWS answers with a normal success body is refused 400 ValidationException and nothing is written. In both cases the HTTP status flips from a 2xx to 400 and the whole success body is absent, so the fixture cannot continue past the step. 2 causes.

Cause 1 of 2: AcceptSubscriptionRequest refuses a request that the ASK ITSELF resolved ACCEPTED, where AWS answers 200 with the request as it stands.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models AcceptSubscriptionRequest as PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, success 200, @idempotent, with required output members id/createdBy/domainId/status/createdAt/updatedAt/requestReason/subscribedPrincipals/subscribedListings, and ValidationException (httpError 400) among its errors. The model does not state WHICH already-resolved requests admit no further accept, so this is recorded behavior only: the recording shows the subscription request already carrying status ACCEPTED before this call — the create step earlier in the same fixture recorded it ACCEPTED (the requester owns the project that published the subscribed listing, so the ask resolved itself) and a GetSubscription read of the materialised access succeeds before this step — and the accept of that request is answered HTTP 200 with the request's own record: status ACCEPTED, its requestReason, its createdAt/updatedAt, its one subscribedPrincipal and its one subscribedListing at the recorded revision. All of those values are per-run (ids, names, timestamps, the reason text); the requirement is the 200 and the request-as-it-stands body. The emulator's own refusal sentence — "The approved subscription is already revoked or unsubscribed." (crate::state::SUBSCRIPTION_ALREADY_DECIDED_MESSAGE, recorded from the service) — names the condition AWS actually refuses on: an approved subscription that has since been REVOKED or unsubscribed. Hypothesis: the service refuses a further accept only once the access the request materialised is gone, not merely because the request reads ACCEPTED; the recording here is an ACCEPTED request whose subscription is still APPROVED (it is revoked later in the same fixture) and AWS accepts the call.
  Emulator: the same call is refused HTTP 400 ValidationException. services/service-com-amazonaws-datazone-datazone/src/ops/accept_subscription_request.rs:307-314 asks SubscriptionRequest::awaits_a_decision() and refuses EVERY request that does not, with message "The approved subscription is already revoked or unsubscribed." — entirely fixed text. services/service-com-amazonaws-datazone-datazone/src/state/subscription_requests.rs:151-160 states that notion explicitly covers a request "already resolved … by the ask itself when the asker owns what it asked for" (crate::state::created_subscription_request_status, same file lines 60-82). So the whole 200 body is absent: the replay reports status 200 -> 400 with $.id, $.status, $.domainId, $.requestReason, $.createdAt, $.createdBy, $.updatedAt, $.subscribedListings and $.subscribedPrincipals all missing.
  Why: a client that accepts a request it just raised — the normal flow when a project subscribes to a listing it owns, where DataZone resolves the ask on creation — gets a validation failure instead of the request record, and the message tells it the subscription was revoked or unsubscribed when the subscription is in fact APPROVED and readable. Because the operation is @idempotent, an SDK retry of a successful accept lands on the same refusal, so a retried call turns a completed grant into a client error. Everything downstream of the accept (reading the returned subscribedListings, persisting the approval record) never runs.
  Fix: the already-decided guard in the AcceptSubscriptionRequest handler, and the notion of "awaits a decision" it shares with RejectSubscriptionRequest — the accept path must not refuse a request whose ACCEPTED status came from the ask resolving itself (and, per the refusal's own wording, must key the refusal on the materialised subscription having been revoked/unsubscribed rather than on the request's terminal status alone), while RejectSubscriptionRequest keeps its own refusal. Note this is NOT a reopen of the fixed issue 20261221T231718Z-datazone-a-redundant-acceptsubscriptionrequest-on-an-already-resolved.md: that one required the refusal for a request an earlier EXPLICIT accept had resolved, and the emulator generalised it to requests the ask itself resolved, which this recording shows AWS accepts. The open issue 20261225T005004Z-datazone-subscription-request-responses-omit-or-mis-source.md names the same fixture step but owns only the forms projection inside the 200 body (its replay key is status 200->200); it does not own this 200->400 flip (the cluster reports an empty owned_by).
  Traces: datazone-subscription-approved-then-revoked#task#14 (representative, cluster of 1).

Cause 2 of 2: CreateDesignation refuses a Cedar designation policy permitting a named permission-group action, which AWS creates.
  AWS: Smithy models CreateDesignation as POST /v2/domains/{domainIdentifier}/designations, success 201, with required input members name and policy (CedarDesignationPolicy, @length 1..10000) and ValidationException (httpError 400); the model constrains policy only by length and documents it as the Cedar permit policy defining what holders may perform — it publishes no catalogue of admissible actions, so which actions are admissible is recorded behavior only. The recording shows a policy whose statements permit a NAMED group action of one entity type together with another type's group-wide AllActions action — of the general form 'permit(principal, action in [Project::Action::"ManageMembership"], resource); permit(principal, action in [DataAgent::Action::"AllActions"], resource);' — being ACCEPTED: HTTP 201 with designationType USER_CREATED, the submitted name, description, deletionProtection and the policy text echoed back verbatim, plus the minted id and createdBy/createdAt/lastUpdatedAt. (The designation name and the domain id in any one recording are per-run values.) The complementary recorded refusal — a policy naming a single OPERATION action such as Project::Action::"DeleteEnvironmentProfile" — is answered 400 ValidationException "Invalid designation policy: Designation policy validation error: the specified action is not a valid action group", so the service distinguishes action GROUPS (admissible, and not limited to the AllActions id) from single operations (refused).
  Emulator: the same create is refused HTTP 400 ValidationException, so the whole 201 body is absent (the replay reports status 201 -> 400 with $.id, $.domainId, $.name, $.description, $.designationType, $.policy, $.deletionProtection, $.createdBy, $.createdAt and $.lastUpdatedAt all missing). crate::state::designation_policy_refusal (services/service-com-amazonaws-datazone-datazone/src/state/designations.rs:162-202) treats the literal action id "AllActions" (PERMISSION_GROUP_ALL_ACTIONS, same file line 135) as the ONLY admissible action id and refuses every other one at lines 193-199 with the self-authored sentence 'policy must permit only permission groups, but it permits <action uid>'; create_designation.rs raises it as ValidationException. A policy permitting a named group action therefore never gets stored.
  Why: a client cannot create a designation whose policy grants a named permission group — the ordinary way a custom designation is written — so every downstream call on that designation (UpdateDesignation, listing it, assigning it to a project membership) is unreachable against the emulator while it succeeds on AWS. Because UpdateDesignation shares the same validator, an existing designation cannot be edited into such a policy either.
  Fix: the designation-policy validation shared by the CreateDesignation and UpdateDesignation handlers (crate::state::designation_policy_refusal) — admitting a permitted action that names a permission GROUP rather than only the group-wide AllActions id, while keeping the recorded refusal of an action that names a single operation. The open issue 20261225T121500Z-datazone-iam-datazone-createdesignation-refuses-an-out-of-group-designation.md concerns only the WORDING of that refusal for an action AWS does refuse; it does not cover a policy AWS ACCEPTS being refused at all, and the cluster reports an empty owned_by.
  Traces: datazone-update-designation-edits-user-created-designation#setup#5 (cluster of 1).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-9370dae6c6e74b749c016af1d703034a-1798222635617): emulator_up true, 50 fixtures replayed, 818 steps, 706 passed, 88 mismatched, 0 errored, 24 blocked, score 86.3%, 10 divergence clusters. Of those 10, six report a non-empty owned_by and are skipped; the two below and the two portalUrl clusters (filed separately) are the net-new ones.

Cause 1 — AcceptSubscriptionRequest, fixture datazone-subscription-approved-then-revoked, step task#14 (verdict mismatch, affected_count 1):
  expected_status 200, actual_status 400
  $.id: missing (expected a SubscriptionRequestId, got None)
  $.status: missing (expected 'ACCEPTED', got None)
  $.domainId: missing (expected the fixture's dzd_ domain id, got None)
  $.requestReason: missing (expected the reason the ask carried, got None)
  $.createdAt / $.createdBy / $.updatedAt: missing (shape-asserted in the recording, got None)
  $.subscribedPrincipals: missing (expected the one subscribing project, got None)
  $.subscribedListings: missing (expected the one subscribed listing at its recorded revision, got None)
  divergence_key: service=datazone|AcceptSubscriptionRequest|status=200->400|keys=$.createdAt,$.createdBy,$.domainId,$.id,$.requestReason,$.status,$.subscribedListings,$.subscribedPrincipals,$.updatedAt,status
  Emulator refusal: HTTP 400, x-amzn-errortype ValidationException, message "The approved subscription is already revoked or unsubscribed." — all fixed text, nothing interpolated (services/service-com-amazonaws-datazone-datazone/src/state/subscription_requests.rs:84-90, raised at src/ops/accept_subscription_request.rs:307-314).
  Context from the same fixture: the CreateSubscriptionRequest step (task#10) agrees with the recording on $.status (only assetListing.forms diverges there, owned by another issue), i.e. BOTH AWS and the emulator record the created request ACCEPTED; and the GetSubscription step (task#12) answers 200 in both, i.e. the access is still held when the accept is made.

Cause 2 — CreateDesignation, fixture datazone-update-designation-edits-user-created-designation, step setup#5 (verdict mismatch, affected_count 1):
  expected_status 201, actual_status 400
  $.designationType: missing (expected 'USER_CREATED', got None)
  $.deletionProtection: missing (expected true, got None)
  $.description: missing (expected the submitted description, got None)
  $.name: missing (expected the submitted designation name — a per-run generated name, got None)
  $.policy: missing (expected the submitted Cedar text echoed verbatim: 'permit (\n    principal,\n    action in [Project::Action::"ManageMembership"],\n    resource\n);\n\npermit (\n    principal,\n    action in [DataAgent::Action::"AllActions"],\n    resource\n);', got None)
  $.domainId / $.id / $.createdAt / $.createdBy / $.lastUpdatedAt: missing, got None
  divergence_key: service=datazone|CreateDesignation|status=201->400|keys=$.createdAt,$.createdBy,$.deletionProtection,$.description,$.designationType,$.domainId,$.id,$.lastUpdatedAt,$.name,$.policy,status
  Emulator refusal: HTTP 400 ValidationException with the self-authored message 'policy must permit only permission groups, but it permits Project::Action::"ManageMembership"' — fixed text plus the offending action uid read from the request (designations.rs:193-199). AWS answers 201 for this policy; its recorded refusal sentence for an action it DOES refuse is the fixed text "Invalid designation policy: Designation policy validation error: the specified action is not a valid action group".

No other member of either response diverges: in both causes the entire divergence is the 2xx -> 400 flip and the consequent absence of the success body.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-subscription-approved-then-revoked, step task#14 (AcceptSubscriptionRequest). Manually: create a V2 DataZone domain and wait for AVAILABLE; create the publishing project and the subscribing project with the SAME caller (so the caller owns the project that publishes the listing); create an asset and publish a listing from it; POST /v2/domains/{domainId}/subscription-requests for that listing — the 201 reports status ACCEPTED, because the ask resolved itself; confirm GetSubscription reports the APPROVED subscription. Now PUT /v2/domains/{domainId}/subscription-requests/{requestId}/accept. Observed: HTTP 400 ValidationException "The approved subscription is already revoked or unsubscribed.". Expected: HTTP 200 carrying the request as it stands (status ACCEPTED, its requestReason, its subscribedPrincipals and subscribedListings, createdAt/updatedAt).
4. Cause 2: fixture datazone-update-designation-edits-user-created-designation, step setup#5 (CreateDesignation). In a V2 domain, POST /v2/domains/{domainId}/designations with deletionProtection true, a description, a unique name and policy 'permit (principal, action in [Project::Action::"ManageMembership"], resource);\n\npermit (principal, action in [DataAgent::Action::"AllActions"], resource);'. Observed: HTTP 400 ValidationException 'policy must permit only permission groups, but it permits Project::Action::"ManageMembership"'. Expected: HTTP 201 with designationType USER_CREATED and the policy echoed back verbatim. For contrast, a policy naming a single operation action (Project::Action::"DeleteEnvironmentProfile") IS refused by AWS, with "Invalid designation policy: Designation policy validation error: the specified action is not a valid action group".
5. Re-replay both bundled bindings to confirm each cause is closed: datazone-subscription-approved-then-revoked#task#14 and datazone-update-designation-edits-user-created-designation#setup#5.
