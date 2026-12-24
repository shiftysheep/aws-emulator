Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-domain-scoped-denied-sweep-4
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-domain-scoped-denied-sweep-4 datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateDataSource|4xx->4xx|$.message
Issue-Key: datazone|CreateDataSource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: datazone|CreateDataSource|4xx->4xx|status
Issue-Key: datazone|CancelSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Key: datazone|GetSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 9abfa5c7629125f427b86a8c808c06829ce6af25

# datazone: 3 net-new causes — a denied CreateDataSource is answered ValidationException, and CancelSubscription/GetSubscription project the asset's formsInput as SubscribedAssetListing.forms

> _Note: this issue was identified against the code base at commit `9abfa5c7629125f427b86a8c808c06829ce6af25`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataSource

## Description
Three net-new datazone wire divergences, all of them response-level defects the emulator authors itself: one refusal path that never consults authorization at all, and one shared SubscribedAssetListing projection reached from two subscription handlers. 3 causes.

Cause 1 of 3: CreateDataSource in a domain the caller is not permitted to use is refused with the emulator's own input validation instead of AWS's authorization refusal.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models CreateDataSource as POST /v2/domains/{domainIdentifier}/data-sources with success 201; its modeled errors include AccessDeniedException (errorKind client, httpError 403, documented "You do not have sufficient access to perform this action.") alongside ValidationException (400), ResourceNotFoundException (404) and ConflictException (409). A caller that is not permitted to create a data source in the named domain is refused BEFORE any member-level validation of the body: HTTP 403, header x-amzn-errortype: AccessDeniedException, message "User is not permitted to perform operation: CreateDataSource". In that message the fixed text is "User is not permitted to perform operation: " and the only variable part is the operation name, taken from the operation the caller invoked; it names no principal, domain or data source. The status, error code and message are taken from the recorded response for this step; that authorization is evaluated before body validation is recorded behavior only (the model does not order its errors).
  Emulator: answers HTTP 400 with x-amzn-errortype: ValidationException and the self-authored message "Both ConnectionIdentifier and EnvironmentIdentifier cannot be empty, either one has to be present" — i.e. the handler runs its connection/environment presence check and never performs a permission check at all, so the denied call is reported as a malformed request.
  Why: a client that branches on the error type takes the wrong branch — it treats a permission problem (widen the caller's policy / use a permitted domain) as a request-shape bug and retries with a different body, which will keep failing; and anything auditing "who may create a data source in this domain" against the emulator concludes the operation is ungoverned, because no deny is ever enforced.
  Fix: the CreateDataSource handler's authorization step in the datazone service crate — the domain-scoped permission check must run before the connectionIdentifier/environmentIdentifier presence validation and must serialize the modeled AccessDeniedException (403, x-amzn-errortype: AccessDeniedException) with the message form above.
  Traces: datazone-domain-scoped-denied-sweep-4#task#13 (representative, cluster of 1).

Cause 2 of 3: CancelSubscription's subscribedListing.item.assetListing.forms is the producer asset's own form input, not the published listing's form output.
  AWS: Smithy models CancelSubscription as PUT /v2/domains/{domainIdentifier}/subscriptions/{identifier}/cancel with success 200 and a required subscribedListing member targeting SubscribedListing, whose item is the SubscribedListingItem union whose assetListing member targets SubscribedAssetListing, whose forms member targets Forms (type string) and is documented "The forms attached to the published asset for which the subscription grant is created." The model constrains forms only to "string", so the document inside it is recorded behavior only: the recording's forms string is the form output of the PUBLISHED LISTING revision the subscription was granted against, keyed by that listing revision's form names and carrying that revision's attributes. The concrete asset names and ids in any one recording are per-run values and are not part of the requirement. Status 200 is unchanged; nothing about the error surface diverges here.
  Emulator: answers the recorded 200 but serves the DataZone internal basic form rebuilt from the producer asset's stored formsInput — a document of the form {"DZ_Internal_Basic_Form":{"name":"<the asset's name from CreateAsset>"}} — so the replay reports value_mismatch on $.subscribedListing.item.assetListing.forms against the recorded (shape-asserted) value.
  Why: a consumer that cancels a subscription and persists the returned assetListing.forms as the record of what was relinquished keys its lookup by the published listing's form name; against the emulator that key is absent and unpublished producer-side asset metadata leaks into a consumer-facing response, so the client renders nothing or renders the wrong document, and later reconciliation against the real listing fails.
  Fix: the shared SubscribedAssetListing response projection reached from the CancelSubscription handler — it must read forms from the listing revision referenced by the subscribed listing, not from the asset's formsInput.
  Traces: datazone-approved-subscription-cancel#task#13 (cluster of 2; the other member is datazone-approved-subscription-cancel#task#16).

Cause 3 of 3: GetSubscription repeats the same substitution on the read path.
  AWS: Smithy models GetSubscription as GET /v2/domains/{domainIdentifier}/subscriptions/{identifier} with success 200 and the same required subscribedListing member, therefore the same SubscribedAssetListing.forms contract cited in Cause 2; the recording shows assetListing.forms carrying the published listing revision's form output.
  Emulator: answers 200 but serves the same asset-formsInput echo, {"DZ_Internal_Basic_Form":{"name":"<asset name>"}}, confirming one shared projection rather than a per-handler bug.
  Why: GetSubscription is the canonical read a consumer polls to learn what it holds; it reports the wrong form document, so any UI or reconciliation built on it disagrees with AWS for every granted subscription, not just for cancelled ones.
  Fix: the same shared SubscribedAssetListing projection, reached from the GetSubscription handler.
  Traces: datazone-approved-subscription-cancel#task#14 (cluster of 2; the other member is datazone-subscription-approved-then-revoked#task#12).

No open issue carries the replay key of any of these three clusters (all three report an empty owned_by and an empty stub_path). Related open issues that do NOT cover them: 20261215T073144Z-datazone-subscription-request-responses-project-the-asset-s.md owns the identical forms substitution only on the subscription-REQUEST write path (CreateSubscriptionRequest, AcceptSubscriptionRequest) and not on CancelSubscription/GetSubscription; 20261222T011017Z-datazone-associategovernedterms-refuses-with-a-self-authored-validationexception.md reports the same class of gap (a self-authored ValidationException standing in for AWS's AccessDeniedException) for AssociateGovernedTerms only; 20261219T114642Z-datazone-iam-2-net-new-causes-updateproject-ignores.md reports missing authorization on UpdateProject only.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 818 steps total, 686 passed, 105 mismatched, 3 errored, 24 blocked, score 83.9%, 18 divergence clusters. The three clusters below are the only ones with BOTH an empty owned_by and an empty stub_path.

Cause 1 — CreateDataSource, fixture datazone-domain-scoped-denied-sweep-4, step task#13 (verdict mismatch, affected_count 1):
  status: expected 403, got 400
  $.message: value_mismatch — expected 'User is not permitted to perform operation: CreateDataSource', got 'Both ConnectionIdentifier and EnvironmentIdentifier cannot be empty, either one has to be present'
  $headers.x-amzn-errortype: shape_mismatch — expected an AccessDeniedException errortype (recorded as <shaped-not-asserted>), got 'ValidationException'
  Smithy cited: CreateDataSource — POST /v2/domains/{domainIdentifier}/data-sources, http code 201; errors AccessDeniedException (403), ConflictException (409), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ThrottlingException (429), ValidationException (400), UnauthorizedException (401), InternalServerException (500). AccessDeniedException: structure, errorKind client, httpError 403, doc 'You do not have sufficient access to perform this action.'

Cause 2 — CancelSubscription, fixture datazone-approved-subscription-cancel, step task#13, expected 200, actual 200 (cluster of 2):
  $.subscribedListing.item.assetListing.forms: value_mismatch
    expected: the published listing revision's form output (the recording asserts the value's shape, not its literal text)
    actual:   '{"DZ_Internal_Basic_Form":{"name":"sim2real-probe-dzsub-asset-e6085fe4"}}' — the asset name there is one run's generated value, not part of the requirement; the defect is the SOURCE of the document
  Members: datazone-approved-subscription-cancel#task#13, datazone-approved-subscription-cancel#task#16.
  Smithy cited: CancelSubscription — PUT /v2/domains/{domainIdentifier}/subscriptions/{identifier}/cancel, http code 200, required output member subscribedListing -> SubscribedListing; SubscribedAssetListing.forms -> com.amazonaws.datazone#Forms (string), doc 'The forms attached to the published asset for which the subscription grant is created.'

Cause 3 — GetSubscription, fixture datazone-approved-subscription-cancel, step task#14, expected 200, actual 200 (cluster of 2):
  $.subscribedListing.item.assetListing.forms: value_mismatch
    expected: the published listing revision's form output
    actual:   '{"DZ_Internal_Basic_Form":{"name":"sim2real-probe-dzsub-asset-e6085fe4"}}' (per-run value)
  Members: datazone-approved-subscription-cancel#task#14, datazone-subscription-approved-then-revoked#task#12.
  Smithy cited: GetSubscription — GET /v2/domains/{domainIdentifier}/subscriptions/{identifier}, http code 200, required output member subscribedListing -> SubscribedListing (same forms contract).

No HTTP status, error code or error message diverges for Causes 2 and 3; Cause 1 diverges on all three.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-domain-scoped-denied-sweep-4, step task#13 (CreateDataSource). Manually: create a V2 domain and wait AVAILABLE, then call POST /v2/domains/{domainId}/data-sources under a caller whose permissions do not allow CreateDataSource in that domain, with name/projectIdentifier/type set and neither environmentIdentifier nor connectionIdentifier present. Observed: 400, x-amzn-errortype: ValidationException, message 'Both ConnectionIdentifier and EnvironmentIdentifier cannot be empty, either one has to be present'. Expected: 403, x-amzn-errortype: AccessDeniedException, message 'User is not permitted to perform operation: CreateDataSource' — the authorization refusal precedes body validation.
4. Cause 2: fixture datazone-approved-subscription-cancel, step task#13 (CancelSubscription). The fixture creates a domain, a producer and a consumer project, a custom asset type, an asset carrying a form, publishes a listing, requests and approves a subscription, then cancels it. Read $.subscribedListing.item.assetListing.forms in the 200 body: it is the asset's own formsInput echo rather than the published listing revision's form output. Repeats at datazone-approved-subscription-cancel#task#16.
5. Cause 3: fixture datazone-approved-subscription-cancel, step task#14 (GetSubscription) — GET the same subscription and read the same JSON path in the 200 body; the same asset-formsInput echo is served. Repeats at datazone-subscription-approved-then-revoked#task#12.
6. Re-replay datazone-domain-scoped-denied-sweep-4#task#13, datazone-approved-subscription-cancel#task#13 and datazone-approved-subscription-cancel#task#14 to confirm all three causes are closed.
