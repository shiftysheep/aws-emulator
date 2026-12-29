Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-subscription-approved-then-revoked
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.forms
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: e5263a44f8f5a579bf71b046215316a69986f716

# datazone AcceptSubscriptionRequest serializes asset-listing forms as a JSON object instead of the modeled Forms string

> _Note: this issue was identified against the code base at commit `e5263a44f8f5a579bf71b046215316a69986f716`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcceptSubscriptionRequest

## Description
1 net-new datazone wire cause. 1 cause.

Cause 1 of 1: AcceptSubscriptionRequest's $.subscribedListings[*].item.assetListing.forms is emitted as a nested JSON object where the model declares a string.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) binds AcceptSubscriptionRequest to PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept with success 200, and its output member subscribedListings (SubscribedListings, @length min 1 max 1, REQUIRED) projects SubscribedListing -> item -> SubscribedAssetListing$forms, which targets com.amazonaws.datazone#Forms - a STRING shape. On the wire that member is therefore a JSON string whose CONTENT is the serialized metadata-forms document attached to the subscribed asset; the requirement is the member's type plus the fact that its text carries that asset's attached forms, never any particular form name or asset name from a single run.
  Emulator: the accept answers 200 (status itself is correct, 200 -> 200) but serializes that member as an OBJECT keyed by form name - replay reports $.subscribedListings[0].item.assetListing.forms value_mismatch with actual '{"DZ_Internal_Basic_Form":{"name":"<asset name>","description":"<asset description>"}}'. The braces are the divergence; the asset name/description inside are this run's generated values and are not part of the requirement.
  Why: a generated SDK deserializes SubscribedAssetListing$forms into a string field, so an object there is a deserialization failure (or a silently dropped required-member subtree) in every language SDK. AcceptSubscriptionRequest is the call that turns a request into a grant, so a client approving a subscription cannot parse the very answer that tells it WHAT it just approved, even though the operation succeeded.
  Fix: the shared SubscribedListing/SubscribedAssetListing response projection reached from the AcceptSubscriptionRequest handler - the forms member must be serialized as the forms document's TEXT (a string), not as a map. Same component family as the already-open issue 20261227T212404Z-datazone-subscription-responses-serialize-asset-listing-forms-as.md, which owns ONLY the CreateSubscriptionRequest / CancelSubscription / GetSubscription clusters; this AcceptSubscriptionRequest cluster reports an EMPTY owned_by, so no open issue carries its replay key and it is net-new. If the projection is centralized, the same edit closes both; if the accept handler builds its own body, it needs its own fix.
  Traces: datazone-subscription-approved-then-revoked#task#14 (representative; cluster size 1).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health answered 200 and the data listener accepts), 50 fixtures replayed, 818 steps total, 707 passed, 94 mismatched, 3 errored, 14 blocked, score 86.4%, 11 divergence clusters.

Cause 1 - AcceptSubscriptionRequest, fixture datazone-subscription-approved-then-revoked, step task#14 (verdict mismatch, affected_count 1):
  expected_status 200, actual_status 200
  $.subscribedListings[0].item.assetListing.forms: value_mismatch (expected a Forms STRING - shape-asserted in the recording, got the object '{"DZ_Internal_Basic_Form":{"name":"sim2real-probe-dz-item-e7838627","description":"weekly inventory snapshot"}}'; the asset name and description shown are this run's generated values and are not part of the requirement)
  divergence_key: service=datazone|AcceptSubscriptionRequest|status=200->200|keys=$.subscribedListings[0].item.assetListing.forms
  owned_by: [] (no open issue carries this replay key)
  stub_path: "" (not blocked by an unimplemented operation)

Model evidence (smithy_query, query=operation, operation=AcceptSubscriptionRequest): http {method PUT, uri /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, code 200}; output member subscribedListings -> SubscribedListings (required, length 1..1) -> SubscribedListing$item -> SubscribedAssetListing$forms -> com.amazonaws.datazone#Forms (string). No other member of this response diverges.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and look at the AcceptSubscriptionRequest cluster.
3. Manually: create a V2 DataZone domain (wait AVAILABLE), create a project, create an asset with a metadata form attached, publish a listing for it, POST /v2/domains/{domainId}/subscription-requests for that listing, then PUT /v2/domains/{domainId}/subscription-requests/{requestId}/accept.
4. Inspect the 200 body at $.subscribedListings[0].item.assetListing.forms. Observed: a JSON object keyed by form name. Expected: a JSON STRING carrying the forms document (com.amazonaws.datazone#Forms is a string shape).
5. Re-replay datazone-subscription-approved-then-revoked#task#14 to confirm the cause is closed.
