Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-approved-subscription-cancel
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.forms
Issue-Key: datazone|CancelSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Key: datazone|GetSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 33738e0e6aeb698700383e1bf4499f9055f249ae

# datazone subscription responses serialize asset-listing forms as a JSON object instead of the modeled Forms string

> _Note: this issue was identified against the code base at commit `33738e0e6aeb698700383e1bf4499f9055f249ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSubscriptionRequest

## Description
3 net-new datazone wire causes that share ONE fault: every response member targeting com.amazonaws.datazone#Forms is emitted as a nested JSON OBJECT instead of the modeled string whose text is the forms document. The subscription read/write surface projects the same SubscribedListing structure in each case, so the same wrong-typed member appears in CreateSubscriptionRequest, CancelSubscription and GetSubscription. 3 causes.

Cause 1 of 3: CreateSubscriptionRequest's $.subscribedListings[*].item.assetListing.forms is an object, not a string.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) defines com.amazonaws.datazone#Forms as a STRING shape, and SubscribedAssetListing$forms targets it ("The forms attached to the published asset for which the subscription grant is created"); AssetListing$forms targets the same string shape. CreateSubscriptionRequest is POST /v2/domains/{domainIdentifier}/subscription-requests with success 201. So on the wire this member is a JSON string whose CONTENT is the serialized metadata-forms document for the subscribed asset (the form name(s) and their field values of that run); the requirement is the member's type and that its text carries the asset's attached forms, never one recording's particular form name or asset name.
  Emulator: the 201 body carries forms as a JSON object (replay reports $.subscribedListings[0].item.assetListing.forms value_mismatch, actual '{"DZ_Internal_Basic_Form":{"name":"<asset name>"}}' — the braces are the divergence; the asset name inside is a per-run value). The HTTP status itself is correct (201 -> 201); the member's shape class is what diverges.
  Why: a generated SDK deserializes SubscribedAssetListing$forms into a string field, so an object there is a deserialization failure (or a silently dropped member) in every language SDK — the client cannot read the create's answer at all, even though the operation succeeded. A client that parses the forms document (the normal way to read which metadata forms travel with a subscribed listing) gets a type error instead.
  Fix: the SubscribedListing/SubscribedAssetListing projection shared by the subscription handlers (the forms member must be serialized as the forms document's TEXT, i.e. a string, not as a map), in the CreateSubscriptionRequest handler's response construction and the shared state projection it calls.
  Traces: datazone-approved-subscription-cancel#task#11 (representative, cluster of 2: also datazone-subscription-approved-then-revoked#task#10).

Cause 2 of 3: CancelSubscription's $.subscribedListing.item.assetListing.forms is an object, not a string.
  AWS: same Smithy shape (Forms = string) reached through SubscribedListing$item -> SubscribedAssetListing$forms; CancelSubscription answers 200 with the cancelled subscription record.
  Emulator: 200 -> 200 but $.subscribedListing.item.assetListing.forms is the nested object '{"DZ_Internal_Basic_Form":{"name":"<asset name>"}}' where a string is modeled.
  Why: identical client impact — the cancel's own answer is undeserializable for the forms member, so a client cannot confirm WHAT it just cancelled from the response.
  Fix: same projection, reached from the CancelSubscription handler.
  Traces: datazone-approved-subscription-cancel#task#13 (cluster of 2: also datazone-approved-subscription-cancel#task#16).

Cause 3 of 3: GetSubscription's $.subscribedListing.item.assetListing.forms is an object, not a string.
  AWS: Smithy GetSubscription is GET /v2/domains/{domainIdentifier}/subscriptions/{identifier}, success 200, with REQUIRED output member subscribedListing (SubscribedListing) whose item -> assetListing.forms targets the Forms string.
  Emulator: 200 -> 200 with the same object-valued forms member.
  Why: GetSubscription is the read a client polls to learn the state of a grant; the required member it returns is wrongly typed, so the poll's response cannot be parsed.
  Fix: same shared projection, reached from the GetSubscription handler (and the same member on any other operation that returns SubscribedListing/AssetListing — ListSubscriptions, GetListing — must be fixed with it).
  Traces: datazone-approved-subscription-cancel#task#14 (cluster of 2: also datazone-subscription-approved-then-revoked#task#12).

All three clusters report an EMPTY owned_by, so no open issue carries their replay keys; an earlier issue about the subscription-request forms projection (20261225T005004Z-datazone-subscription-request-responses-omit-or-mis-source.md) is no longer in the open set and therefore covers nothing here. The open issue 20261225T185415Z-datazone-over-strict-validation-refuses-two-requests-aws.md touches the same fixtures but owns only the 2xx->400 flips of AcceptSubscriptionRequest/CreateDesignation.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 50 fixtures replayed, 818 steps, 708 passed, 89 mismatched, 1 errored, 20 blocked, score 86.6%, 10 divergence clusters (2 of them owned by an open issue, 0 stub-blocked).

Cause 1 — CreateSubscriptionRequest, fixture datazone-approved-subscription-cancel, step task#11 (verdict mismatch, affected_count 2):
  expected_status 201, actual_status 201
  $.subscribedListings[0].item.assetListing.forms: value_mismatch (expected a Forms STRING — shape-asserted in the recording, got the object '{"DZ_Internal_Basic_Form":{"name":"sim2real-probe-dzsub-asset-ab59f7fc"}}'; the asset name shown is this run's generated name and is not part of the requirement)
  divergence_key: service=datazone|CreateSubscriptionRequest|status=201->201|keys=$.subscribedListings[0].item.assetListing.forms
  affected: datazone-approved-subscription-cancel#task#11, datazone-subscription-approved-then-revoked#task#10

Cause 2 — CancelSubscription, fixture datazone-approved-subscription-cancel, step task#13 (verdict mismatch, affected_count 2):
  expected_status 200, actual_status 200
  $.subscribedListing.item.assetListing.forms: value_mismatch (expected a Forms string, got the same nested object)
  divergence_key: service=datazone|CancelSubscription|status=200->200|keys=$.subscribedListing.item.assetListing.forms
  affected: datazone-approved-subscription-cancel#task#13, datazone-approved-subscription-cancel#task#16

Cause 3 — GetSubscription, fixture datazone-approved-subscription-cancel, step task#14 (verdict mismatch, affected_count 2):
  expected_status 200, actual_status 200
  $.subscribedListing.item.assetListing.forms: value_mismatch (expected a Forms string, got the same nested object)
  divergence_key: service=datazone|GetSubscription|status=200->200|keys=$.subscribedListing.item.assetListing.forms
  affected: datazone-approved-subscription-cancel#task#14, datazone-subscription-approved-then-revoked#task#12

Model evidence: smithy_query(shape="Forms") -> {"shape_id": "com.amazonaws.datazone#Forms", "type": "string"}; smithy_query(shape="SubscribedAssetListing") -> member forms targets Forms; smithy_query(shape="AssetListing") -> member forms targets Forms. No other member of any of these three responses diverges.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Manually: create a V2 DataZone domain (wait AVAILABLE), create a project, create an asset with a metadata form attached, publish a listing for it, then POST /v2/domains/{domainId}/subscription-requests for that listing with a requestReason. Inspect the 201 body at $.subscribedListings[0].item.assetListing.forms. Observed: a JSON object keyed by form name. Expected: a JSON STRING carrying the forms document (com.amazonaws.datazone#Forms is a string shape).
4. GET /v2/domains/{domainId}/subscriptions/{subscriptionId} and inspect $.subscribedListing.item.assetListing.forms — same object-instead-of-string.
5. PUT /v2/domains/{domainId}/subscriptions/{subscriptionId}/cancel and inspect $.subscribedListing.item.assetListing.forms — same.
6. Re-replay every bundled binding to confirm all three causes are closed: datazone-approved-subscription-cancel#task#11, datazone-approved-subscription-cancel#task#13 and datazone-approved-subscription-cancel#task#14.
