Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-accepted-subscription-request-listed-and-held
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-accepted-subscription-request-listed-and-held datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|ListSubscriptionRequests|2xx->2xx|$.items[*].subscribedListings[*].item.assetListing.forms
Issue-Key: datazone|CreateSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.forms
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.forms
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 8215790fcf55c2d9878421eb4ce39625f50afd42

# datazone: subscription-request responses omit or mis-source SubscribedAssetListing.forms (3 causes)

> _Note: this issue was identified against the code base at commit `8215790fcf55c2d9878421eb4ce39625f50afd42`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSubscriptionRequests

## Description
Three net-new datazone wire divergences, all of them the SAME response projection reached from the three subscription-REQUEST handlers: SubscribedAssetListing.forms inside subscribedListings[].item.assetListing. On two of the three paths the member is omitted from an otherwise-correct 200/201 body; on the third it is present but carries the producer asset's own formsInput instead of the published listing revision's form output. The HTTP status and the error surface are correct on all three; the defect is purely the source (or absence) of one body member. 3 causes.

Shared model contract (cited once, applies to all three causes): Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) gives every subscription-request response a required subscribedListings member (list, length min 1 / max 1) of SubscribedListing; SubscribedListing.item is the SubscribedListingItem union whose assetListing member targets SubscribedAssetListing; SubscribedAssetListing.forms targets com.amazonaws.datazone#Forms (type: string) and is documented "The forms attached to the published asset for which the subscription grant is created." The model constrains forms only to "string", so WHICH document goes in it is recorded behavior only: the recordings show the form output of the PUBLISHED LISTING revision the request was raised against, keyed by that revision's form names and carrying that revision's attributes — present on every subscription-request response, including the list path. Concrete asset names/ids in any one recording are per-run generated values and are not part of the requirement.

Cause 1 of 3: ListSubscriptionRequests omits assetListing.forms entirely.
  AWS: Smithy models ListSubscriptionRequests as GET /v2/domains/{domainIdentifier}/subscription-requests, success 200, required output member items -> SubscriptionRequests (of SubscriptionRequestSummary), each with the required subscribedListings member and therefore the SubscribedAssetListing.forms contract above. The recording for this step shows items[0].subscribedListings[0].item.assetListing.forms PRESENT and carrying the listing revision's form output — for an asset published with no custom form that document is the DataZone internal basic form keyed by the listing's form name (the asset name inside it is a per-run value, not part of the requirement). Status 200; no error surface is involved.
  Emulator: answers 200 with the item and its subscribedListings, but $.items[0].subscribedListings[0].item.assetListing.forms is absent (replay reports `missing`, got None) — the list-path summary projection never populates forms at all.
  Why: a consumer that enumerates pending/held subscription requests and reads each request's attached forms to decide what it is about gets no forms document from the list call. Against AWS the field is there, so the client either renders an empty panel or is forced into a per-request follow-up read it would not need on AWS; code that dereferences the member without a null guard (the model marks it optional but AWS always populates it here) fails outright.
  Fix: the SubscriptionRequestSummary / SubscribedAssetListing response projection used by the ListSubscriptionRequests handler in the datazone service crate — it must populate forms from the subscribed listing's revision, the same as the single-request read paths.
  Traces: datazone-accepted-subscription-request-listed-and-held#task#11 (representative, cluster of 1).

Cause 2 of 3: CreateSubscriptionRequest serves the producer asset's formsInput as assetListing.forms.
  AWS: Smithy models CreateSubscriptionRequest as POST /v2/domains/{domainIdentifier}/subscription-requests with the required subscribedListings output member (the replay records success 201 for this step), hence the same forms contract. The recorded response's forms is the published listing revision's form OUTPUT (the recording asserts the value's shape, not its literal text).
  Emulator: answers the recorded 201 but serves the document the producer supplied to CreateAsset as formsInput, verbatim — of the general form {"<custom form type name>":{"<attribute>":"<value>", ...}} (one recording shows {"Feed":{"region_code":"emea","refresh":"hourly"}}; those names/values are that run's inputs, the defect is the SOURCE of the document) — so the replay reports value_mismatch on $.subscribedListings[0].item.assetListing.forms.
  Why: unpublished producer-side asset metadata leaks into a consumer-facing response, and the key a consumer looks the form up by (the listing revision's form name) is absent. A client that persists the returned forms as the record of what it requested stores a document that will not reconcile against the real listing.
  Fix: the shared SubscribedAssetListing projection reached from the CreateSubscriptionRequest handler — read forms from the listing revision referenced by the subscribed listing, not from the asset's stored formsInput.
  Traces: datazone-approved-subscription-cancel#task#11 (cluster of 2; the other member is datazone-subscription-approved-then-revoked#task#10).

Cause 3 of 3: AcceptSubscriptionRequest omits assetListing.forms entirely.
  AWS: Smithy models AcceptSubscriptionRequest as PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, success 200, with the same required subscribedListings member and the same forms contract; the recording shows forms present (shape-asserted) on the approval response.
  Emulator: answers 200 but $.subscribedListings[0].item.assetListing.forms is absent (replay reports `missing`, got None) — so the approval response drops the member rather than mis-sourcing it, confirming the projection is populated inconsistently per handler rather than from one shared source.
  Why: approval is the response a consumer persists as the record of the grant it was given; with forms absent the consumer has no form document for the asset it now holds, and any reconciliation or UI built on the approval payload disagrees with AWS for every approved request.
  Fix: the same shared SubscribedAssetListing projection, reached from the AcceptSubscriptionRequest handler.
  Traces: datazone-subscription-approved-then-revoked#task#14 (representative, cluster of 1).

No open issue carries the replay key of any of these three clusters (all three report an empty owned_by and an empty stub_path). Related issues that do NOT cover them: 20261215T073144Z-datazone-subscription-request-responses-project-the-asset-s.md reported the formsInput substitution on CreateSubscriptionRequest/AcceptSubscriptionRequest but is RESOLVED (fixed), and the corpus still diverges on those two paths in the forms above, so it does not cover them; 20261223T171614Z-datazone-3-net-new-causes-a-denied-createdatasource.md owns the identical substitution only on CancelSubscription/GetSubscription (the subscription read/cancel paths, clusters 3 and 4 of this replay) and not on the subscription-request paths; 20261221T231718Z-datazone-a-redundant-acceptsubscriptionrequest-on-an-already-resolved.md concerns AcceptSubscriptionRequest's refusal of an already-resolved request, not its response body.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-a09f2ce8d8ae405a9e85c649659b7446-1798157835863): emulator_up true, 50 fixtures replayed, 818 steps total, 700 passed, 91 mismatched, 3 errored, 24 blocked, score 85.6%, 10 divergence clusters. The three clusters below are the only ones with BOTH an empty owned_by and an empty stub_path; the other seven are owned by open issues.

Cause 1 — ListSubscriptionRequests, fixture datazone-accepted-subscription-request-listed-and-held, step task#11 (verdict mismatch, affected_count 1), expected 200, actual 200:
  $.items[0].subscribedListings[0].item.assetListing.forms: missing
    expected: a forms document carrying the published listing revision's form output (the recording's literal text was the DataZone internal basic form keyed form, with a per-run asset name inside it)
    actual:   None — member absent from the response
  divergence_key: service=datazone|ListSubscriptionRequests|status=200->200|keys=$.items[0].subscribedListings[0].item.assetListing.forms
  Smithy cited: ListSubscriptionRequests — GET /v2/domains/{domainIdentifier}/subscription-requests, http code 200, required output member items -> SubscriptionRequests; SubscriptionRequestSummary.subscribedListings required -> SubscribedListings; SubscribedListing.item -> SubscribedListingItem (union) -> SubscribedAssetListing.forms -> com.amazonaws.datazone#Forms (string), doc 'The forms attached to the published asset for which the subscription grant is created.'

Cause 2 — CreateSubscriptionRequest, fixture datazone-approved-subscription-cancel, step task#11 (verdict mismatch, affected_count 2), expected 201, actual 201:
  $.subscribedListings[0].item.assetListing.forms: value_mismatch
    expected: the published listing revision's form output (recording asserts the value's shape, not its literal text)
    actual:   '{"Feed":{"region_code":"emea","refresh":"hourly"}}' — the producer asset's own formsInput echoed back; the form type name and attribute values there are that run's inputs, the defect is the SOURCE of the document
  Members: datazone-approved-subscription-cancel#task#11, datazone-subscription-approved-then-revoked#task#10.
  divergence_key: service=datazone|CreateSubscriptionRequest|status=201->201|keys=$.subscribedListings[0].item.assetListing.forms
  Smithy cited: CreateSubscriptionRequest — POST /v2/domains/{domainIdentifier}/subscription-requests, required output member subscribedListings -> SubscribedListings (length 1..1); same SubscribedAssetListing.forms contract.

Cause 3 — AcceptSubscriptionRequest, fixture datazone-subscription-approved-then-revoked, step task#14 (verdict mismatch, affected_count 1), expected 200, actual 200:
  $.subscribedListings[0].item.assetListing.forms: missing
    expected: the published listing revision's form output (shape-asserted)
    actual:   None — member absent from the response
  divergence_key: service=datazone|AcceptSubscriptionRequest|status=200->200|keys=$.subscribedListings[0].item.assetListing.forms
  Smithy cited: AcceptSubscriptionRequest — PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, http code 200, required output member subscribedListings -> SubscribedListings; same forms contract.

No HTTP status, error code or error message diverges for any of the three causes — every divergence is on the single JSON path $…subscribedListings[*].item.assetListing.forms.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-accepted-subscription-request-listed-and-held, step task#11 (ListSubscriptionRequests). Manually: create a V2 domain and wait AVAILABLE, create a producer and a consumer project, create an asset and publish a listing, raise a subscription request against that listing and accept it, then GET /v2/domains/{domainId}/subscription-requests. Read $.items[0].subscribedListings[0].item.assetListing.forms in the 200 body. Observed: the member is absent. Expected: present, carrying the published listing revision's form output.
4. Cause 2: fixture datazone-approved-subscription-cancel, step task#11 (CreateSubscriptionRequest). In the same setup, POST /v2/domains/{domainId}/subscription-requests with subscribedPrincipals (the consumer project), subscribedListings (the published listing) and a requestReason, where the underlying asset was created with a custom form (formsInput). Read $.subscribedListings[0].item.assetListing.forms in the 201 body. Observed: the asset's formsInput echoed verbatim. Expected: the published listing revision's form output. Repeats at datazone-subscription-approved-then-revoked#task#10.
5. Cause 3: fixture datazone-subscription-approved-then-revoked, step task#14 (AcceptSubscriptionRequest). PUT /v2/domains/{domainId}/subscription-requests/{requestId}/accept and read $.subscribedListings[0].item.assetListing.forms in the 200 body. Observed: the member is absent. Expected: present, carrying the published listing revision's form output.
6. Re-replay all three bundled bindings to confirm every cause is closed: datazone-accepted-subscription-request-listed-and-held#task#11, datazone-approved-subscription-cancel#task#11 and datazone-subscription-approved-then-revoked#task#14.
