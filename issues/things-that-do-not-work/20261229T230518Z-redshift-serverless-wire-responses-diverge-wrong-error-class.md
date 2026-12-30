Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-serverless-endpoint-access-owner-account-and-page-size-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-serverless-endpoint-access-owner-account-and-page-size-bounds redshift-serverless-snapshot-listings-page-size-bounds
Issue-Shape-Id: com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Key: redshift-serverless|CreateEndpointAccess|4xx->4xx|$.__type
Issue-Key: redshift-serverless|CreateEndpointAccess|4xx->4xx|$.message
Issue-Key: redshift-serverless|ListSnapshots|2xx->2xx|$.snapshotMessage
Issue-Finder-Service: com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Trace-Services: com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Commit: 2e0476ab01d6777d769a189b5b004f1c1870d908

# redshift-serverless wire responses diverge: wrong error class on CreateEndpointAccess and ListSnapshots 200 body omits snapshots

> _Note: this issue was identified against the code base at commit `2e0476ab01d6777d769a189b5b004f1c1870d908`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpointAccess

## Description
2 net-new causes in the redshift-serverless emulator, both replayed against the awsJson wire surface of com.amazonaws.redshiftserverless. Each is an independent defect and each must be closed before this issue is submitted.

Cause 1 of 2 — CreateEndpointAccess reports a generic constraint ValidationException instead of ResourceNotFoundException for an absent workgroup (fixture redshift-serverless-endpoint-access-owner-account-and-page-size-bounds, step task#4).
AWS: a CreateEndpointAccess call naming a workgroupName that does not exist is refused as ResourceNotFoundException. The recorded response is HTTP 400 with body __type "ResourceNotFoundException" and message "Serverless workgroup <workgroupName> not found." — the fixed text is "Serverless workgroup " ... " not found." and the only variable part is the workgroup name taken verbatim from the request's workgroupName member (in the recording that value is a probe-generated name, which is NOT part of the requirement). Smithy: CreateEndpointAccess models ResourceNotFoundException (errorKind client) and ValidationException (errorKind client, httpError 400); input member ownerAccount targets OwnerAccount with @length min 1/max 12 and @pattern "(\\d{12})". Note the recorded status for this not-found response is 400, not the model's default 404 for ResourceNotFoundException — the recording governs the wire, and the emulator already answers 400 here, so only the body's __type and message diverge. Hypothesis: the real service resolves the named workgroup before reporting the ownerAccount constraint, so the resource error wins for a request that violates both.
Emulator: the request is refused in the centralized pre-handler modeled-constraint validation, which answers HTTP 400 with __type "ValidationException" and message "1 validation error detected: Value '<ownerAccount>' at 'ownerAccount' failed to satisfy constraint: Member must have length less than or equal to 12". The operation's own handler is never reached (it is still scaffolded and returns not_implemented), so no workgroup lookup happens at all.
Why: a client that probes for a workgroup, or that branches on __type to decide whether to create the workgroup and retry, sees an input-validation failure instead of a resource-not-found failure. It surfaces a bogus "invalid ownerAccount" to the caller and never learns the workgroup is missing, so provisioning flows that create-on-not-found stall permanently.
Fix: CreateEndpointAccess's validation/handler in the redshift-serverless service crate — resolve workgroupName against the stored workgroups and return ResourceNotFoundException with AWS's wording before (or in place of) reporting the ownerAccount length/pattern violation for a request that names a workgroup which does not exist.
Traces: redshift-serverless-endpoint-access-owner-account-and-page-size-bounds#task#4. Handler: services/service-com-amazonaws-redshiftserverless-redshiftserverless/src/ops/create_endpoint_access.rs lines 157-175.

Cause 2 of 2 — ListSnapshots omits the snapshots member from an otherwise-correct 200 response (fixture redshift-serverless-snapshot-listings-page-size-bounds, step task#2).
AWS: ListSnapshots always returns the snapshots member in a 200 response, and returns it as an EMPTY JSON array when no stored snapshot matches the request's narrowing members — the member is never elided. Smithy: ListSnapshotsResponse members nextToken (String) and snapshots (SnapshotList); ListSnapshots is @paginated with items=snapshots, so the items member is what a paginator reads on every page. Recorded response: HTTP 200 with snapshots present and empty.
Emulator: the replayed 200 response does not carry that member — the replay reports "$.snapshotMessage: missing (expected {'snapshots': []}, got None)", i.e. the expected body member is absent from what the emulator served. Status matched (200 -> 200); only the body shape diverges.
Why: an SDK paginator or client that reads the items member off each page gets a null/absent value instead of an empty list, so iteration over a namespace with no snapshots raises rather than terminating cleanly on an empty page. "No snapshots" and "field absent" are different answers to the client.
Fix: the ListSnapshots output path in the redshift-serverless service crate — the handler/serializer must emit snapshots on every 200, serializing an empty page as [] rather than dropping the member.
Traces: redshift-serverless-snapshot-listings-page-size-bounds#task#2. Handler: services/service-com-amazonaws-redshiftserverless-redshiftserverless/src/ops/list_snapshots.rs lines 204-209 (returns snapshots: Some(page.items...)), so the elision is in the output serialization of an empty list rather than in the page computation.

## Evidence
Cause 1 — fixture redshift-serverless-endpoint-access-owner-account-and-page-size-bounds, step task#4, operation CreateEndpointAccess, verdict mismatch, expected_status 400, actual_status 400.
Replay detail, verbatim:
  $.__type: value_mismatch (expected 'ResourceNotFoundException', got 'ValidationException')
  $.message: value_mismatch (expected 'Serverless workgroup sim2real-probe-rswg-absent-d356a1aa not found.', got "1 validation error detected: Value '0000000000000' at 'ownerAccount' failed to satisfy constraint: Member must have length less than or equal to 12")
Expected: 400 / __type ResourceNotFoundException / message "Serverless workgroup <workgroupName> not found." (fixed text around the request's workgroupName; the recorded name sim2real-probe-rswg-absent-d356a1aa is this run's value, not the requirement).
Actual:   400 / __type ValidationException / generic constraint message naming member 'ownerAccount' and the 12-character limit.
Smithy evidence: CreateEndpointAccess errors include ResourceNotFoundException and ValidationException; input member ownerAccount -> OwnerAccount @length{min 1,max 12} @pattern "(\\d{12})".

Cause 2 — fixture redshift-serverless-snapshot-listings-page-size-bounds, step task#2, operation ListSnapshots, verdict mismatch, expected_status 200, actual_status 200.
Replay detail, verbatim:
  $.snapshotMessage: missing (expected {'snapshots': []}, got None)
Expected: 200 body carrying snapshots as an empty array.
Actual:   200 body with that member absent.
Smithy evidence: ListSnapshotsResponse.snapshots -> SnapshotList; ListSnapshots @paginated items=snapshots.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
2. Cause 1: replay fixture redshift-serverless-endpoint-access-owner-account-and-page-size-bounds, step task#4 — a CreateEndpointAccess call naming a workgroupName that was never created (and an ownerAccount longer than 12 digits). Observe HTTP 400 with __type ValidationException about 'ownerAccount' where the recording has __type ResourceNotFoundException and message "Serverless workgroup <workgroupName> not found.".
3. Cause 2: replay fixture redshift-serverless-snapshot-listings-page-size-bounds, step task#2 — a ListSnapshots call whose narrowing members match no stored snapshot. Observe a 200 whose body omits snapshots where the recording carries "snapshots": [].
4. Both steps pass when CreateEndpointAccess resolves the workgroup before reporting the ownerAccount constraint, and ListSnapshots always serializes snapshots (empty array for an empty page).
