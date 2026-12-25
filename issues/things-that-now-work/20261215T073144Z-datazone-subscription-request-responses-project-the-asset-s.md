Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-approved-subscription-cancel
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.forms
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.forms
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 698525e16f016f0ceb01b62f713bfbc3886b4f1d

# datazone subscription-request responses project the asset's own formsInput as SubscribedAssetListing.forms

> _Note: this issue was identified against the code base at commit `698525e16f016f0ceb01b62f713bfbc3886b4f1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSubscriptionRequest

## Description
The emulator's SubscribedAssetListing projection on the subscription-REQUEST write path (CreateSubscriptionRequest and AcceptSubscriptionRequest, both of which return subscribedListings[*].item.assetListing) emits the producer asset's own stored form input instead of the published listing's form output, so the forms string it serves has a different content shape from the one AWS records. Both operations answer with the status the recording carries, so this is purely a body-content defect in one shared serializer. 2 causes.

Cause 1 of 2: CreateSubscriptionRequest's subscribedListings[0].item.assetListing.forms is the asset's formsInput echo, not the listing's form output.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models CreateSubscriptionRequest (POST /v2/domains/{domainIdentifier}/subscription-requests) with a required subscribedListings member targeting SubscribedListings; each element's item is the SubscribedListingItem union whose assetListing member targets SubscribedAssetListing, whose forms member targets Forms (type string) and is documented '<p>The forms attached to the published asset for which the subscription grant is created.</p>'. The model constrains forms only to 'string', so the document structure inside it is recorded behavior only: the recording's forms string is the form output of the PUBLISHED LISTING revision being subscribed to (keyed by the listing's form names and carrying that revision's attributes). The concrete names/ids in any one recording are per-run values and are not part of the requirement.
  Emulator: answers the recorded status (201) but the forms string is the DataZone internal basic form rebuilt from the producer asset's own stored formsInput, e.g. a document of the form {"DZ_Internal_Basic_Form":{"name":"<asset name from the request>"}} - it carries the asset's input attributes rather than the published listing revision's form output, which is why the replay reports value_mismatch against the recorded (shape-asserted) value.
  Why: a consumer that creates a subscription request and then reads the returned assetListing.forms to render which published content it asked for keys its lookup by the published form name; against the emulator that key is absent and the producer's raw asset-form input leaks into the consumer-facing view, so the client either renders nothing or renders unpublished producer metadata.
  Fix: the shared SubscribedAssetListing response projection used by the CreateSubscriptionRequest handler - it must read forms from the listing revision referenced by the subscribed listing, not from the asset's formsInput.
  Traces: datazone-approved-subscription-cancel#task#11 (representative); the same cluster also covers datazone-subscription-approved-then-revoked#task#10.

Cause 2 of 2: AcceptSubscriptionRequest repeats the same substitution on its own response.
  AWS: Smithy models AcceptSubscriptionRequest (PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, HTTP 200) with the same required subscribedListings member and therefore the same SubscribedAssetListing.forms contract cited above; the recording shows the approved request's assetListing.forms carrying the published listing revision's form output.
  Emulator: answers 200 but serves the asset's formsInput echo - here a document of the form {"DZ_Internal_Basic_Form":{"name":"<asset name>","description":"<asset description>"}} - so the approval response disagrees with AWS on the same member as Cause 1, confirming one shared projection rather than two per-handler bugs.
  Why: the accept response is what a producer-side approval workflow persists as the record of what was granted; it records the wrong form document, and any later reconciliation against the real listing fails.
  Fix: the same shared SubscribedAssetListing projection, reached from the AcceptSubscriptionRequest handler.
  Traces: datazone-subscription-approved-then-revoked#task#14.

Related open issue, which does NOT cover either cause (the replay reports both clusters with an empty owned_by): 'datazone subscription read and mutate responses omit pushedSubscription and updatedBy and project the wrong assetListing forms' (20261212T223444Z-datazone-subscription-read-and-mutate-responses-omit-pushedsubscription.md) owns the same forms defect only on the subscription READ/cancel/revoke surface (GetSubscription, ListSubscriptions, CancelSubscription, RevokeSubscription). The earlier issue that did own the CreateSubscriptionRequest/AcceptSubscriptionRequest forms projection (20261211T165818Z-datazone-subscribedassetlisting-forms-diverges-on-createsubscriptionrequest-and-is.md) is no longer open and therefore covers nothing here.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 783 steps, 541 passed, 168 mismatched, score 69.1%, 46 divergence clusters. Both clusters below have an empty owned_by and an empty stub_path.

Cause 1 - CreateSubscriptionRequest, expected 201, actual 201 (cluster of 2 steps):
  $.subscribedListings[0].item.assetListing.forms: value_mismatch
    expected: the published listing revision's form output (the recording asserts the value's shape, not its literal text)
    actual:   '{"DZ_Internal_Basic_Form":{"name":"sim2real-probe-dzsub-asset-a26dc1ff"}}' - the asset name here is a per-run value; the defect is the source of the document, not this string
  Members: datazone-approved-subscription-cancel#task#11, datazone-subscription-approved-then-revoked#task#10.

Cause 2 - AcceptSubscriptionRequest, expected 200, actual 200 (cluster of 1 step):
  $.subscribedListings[0].item.assetListing.forms: value_mismatch
    expected: the published listing revision's form output
    actual:   '{"DZ_Internal_Basic_Form":{"name":"sim2real-probe-dz-item-95090fbe","description":"weekly inventory snapshot"}}' (per-run values)
  Member: datazone-subscription-approved-then-revoked#task#14.

No HTTP status, error code or error message diverges for either cause. Smithy cited: SubscribedAssetListing.forms -> com.amazonaws.datazone#Forms (string), doc 'The forms attached to the published asset for which the subscription grant is created'; CreateSubscriptionRequestOutput and AcceptSubscriptionRequestOutput both carry the required subscribedListings -> SubscribedListings.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-approved-subscription-cancel, step task#11 (CreateSubscriptionRequest). The fixture creates a domain, a producer and a consumer project, a custom asset type, an asset carrying a form, publishes a listing, then requests a subscription. Read $.subscribedListings[0].item.assetListing.forms in the 201 body: it is the asset's own form input rather than the published listing revision's form output. Repeats at datazone-subscription-approved-then-revoked#task#10.
4. Cause 2: fixture datazone-subscription-approved-then-revoked, step task#14 (AcceptSubscriptionRequest) - approve the request and read the same JSON path in the 200 body; the same asset-formsInput echo is served.
