Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-update-designation-edits-user-created-designation
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-update-designation-edits-user-created-designation
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|GetDesignation|2xx->2xx|$.description
Issue-Key: datazone|GetDesignation|2xx->2xx|$.name
Issue-Key: datazone|GetDesignation|2xx->2xx|$.policy
Issue-Key: datazone|GetDesignation|4xx->2xx|$.message
Issue-Key: datazone|GetDesignation|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|GetDesignation|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: e5263a44f8f5a579bf71b046215316a69986f716

# datazone designation mutations are not persisted: update and delete leave the stored designation unchanged

> _Note: this issue was identified against the code base at commit `e5263a44f8f5a579bf71b046215316a69986f716`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDesignation

## Description
2 net-new datazone wire causes that share ONE fault: write operations on a USER_CREATED designation do not reach the stored designation record. UpdateDesignation's edits and DeleteDesignation's removal are both lost, so the authoritative read (GetDesignation) keeps answering the designation exactly as it was created. 2 causes.

Cause 1 of 2: after UpdateDesignation, GetDesignation still returns the pre-update name, description and policy.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) binds UpdateDesignation to PATCH /v2/domains/{domainIdentifier}/designations/{identifier} with optional input members name (DesignationName, @length 1..64, @pattern ^[\w -]+$), description (Description, @length max 2048, sensitive), policy (CedarDesignationPolicy, @length 1..10000) and deletionProtection, and answers 200 with the UPDATED record (required output members name, policy, deletionProtection, designationType, lastUpdatedAt). GetDesignation is GET /v2/domains/{domainIdentifier}/designations/{identifier}, @readonly, 200, returning the same record. AWS semantics: the PATCH mutates the designation, so a subsequent GetDesignation returns the members as the PATCH set them (each supplied member replaced, members omitted from the PATCH left as they were, lastUpdatedAt advanced). The requirement is that the read reflects the write; the particular name/description/policy text is whatever the client sent, not a fixed value.
  Emulator: the read answers 200 with the values the designation was CREATED with: $.name value_mismatch (expected the renamed value the PATCH sent, got the original created name), $.description value_mismatch (expected the updated description, got 'original description'), $.policy value_mismatch (expected the Cedar policy the PATCH sent, which permits action in [Project::Action::"AllActions"], got the pre-update policy permitting action in [Project::Action::"ManageMembership"]). The PATCH's own 200 response did not diverge, so the emulator reports success and echoes the new values while the stored record is untouched.
  Why: a client that edits a designation and then re-reads it (the normal read-after-write check, and what console/IaC reconciliation does) sees its edit silently reverted - the API reported success, so the client believes the new name/description/policy are in force while authorization continues to evaluate the OLD Cedar policy. Narrowing or widening a designation's permissions therefore has no effect, which is a security-relevant divergence, and any convergence loop re-PATCHes forever.
  Hypothesis: the UpdateDesignation handler builds its response from the request instead of writing the merged record back to state.
  Fix: the UpdateDesignation handler's state mutation (persist the merged designation - supplied members replaced, omitted members preserved, lastUpdatedAt advanced - and serve GetDesignation from that stored record).
  Traces: datazone-update-designation-edits-user-created-designation#task#7 (representative; cluster size 1).

Cause 2 of 2: after DeleteDesignation, GetDesignation still answers 200 with the designation instead of 404 ResourceNotFoundException.
  AWS: Smithy binds DeleteDesignation to DELETE /v2/domains/{domainIdentifier}/designations/{identifier} with success 204 and an empty output, and models ResourceNotFoundException (httpError 404) on GetDesignation. After a successful delete the designation no longer exists, so GetDesignation on that id answers 404 ResourceNotFoundException with x-amzn-errortype: ResourceNotFoundException and a message of the "<ResourceType> not found" form - fixed text 'Designation not found' for this resource class (the recorded response asserts exactly that message; where a DataZone not-found message carries variable parts they are the identifier(s) from the request, never values from a particular run).
  Emulator: GetDesignation on the deleted id answers 200 with the full designation body - replay reports status expected 404, got 200; $.message missing (expected 'Designation not found', got None); $headers.x-amzn-errortype missing (expected the error type header, got None). The delete reported success but removed nothing.
  Why: deletion is unobservable. A client that deletes a designation and polls for its disappearance never terminates; a test or IaC destroy that asserts the 404 fails; and worse, the designation remains usable for authorization after the client was told it was deleted. Error-handling paths keyed on ResourceNotFoundException never fire, so a re-create of the same name collides against a record the client believes is gone.
  Fix: the DeleteDesignation handler's state mutation (remove the designation from the domain's designation store, honouring deletionProtection), plus the GetDesignation handler's not-found path (404 ResourceNotFoundException, x-amzn-errortype ResourceNotFoundException, message 'Designation not found') for an id the domain no longer holds.
  Traces: datazone-update-designation-edits-user-created-designation#task#12 (cluster size 1).

Neither cluster is owned: both report an EMPTY owned_by and an empty stub_path, so no open issue carries their replay keys. The open issue 20261228T172202Z-datazone-iam-datazone-createprojectmembership-answers-an-unmodeled-notimplemented-501-for.md touches USER_CREATED_DESIGNATION too, but it owns only CreateProjectMembership's 501, not the designation read/write surface; 20261224T202645Z-datazone-getnotebook-updatenotebook-on-a-notebook-id-the.md is about notebooks, not designations.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health answered 200 and the data listener accepts), 50 fixtures replayed, 818 steps total, 707 passed, 94 mismatched, 3 errored, 14 blocked, score 86.4%, 11 divergence clusters.

Cause 1 - GetDesignation after UpdateDesignation, fixture datazone-update-designation-edits-user-created-designation, step task#7 (verdict mismatch, affected_count 1):
  expected_status 200, actual_status 200
  $.description: value_mismatch (expected 'updated description', got 'original description')
  $.name: value_mismatch (expected the renamed designation name, got the original created name - 'sim2real-desig-renamed-0d5101cb' vs 'sim2real-desig-8276cfb7'; both are this run's generated names, the requirement is that the read returns the name the PATCH set)
  $.policy: value_mismatch (expected the PATCHed Cedar policy 'permit (\n    principal,\n    action in [Project::Action::"AllActions"],\n    resource\n);\n\npermit (\n    principal,\n    action in [DataAgent::Action::"AllActions"],\n    resource\n);', got the pre-update policy with Project::Action::"ManageMembership")
  divergence_key: service=datazone|GetDesignation|status=200->200|keys=$.description,$.name,$.policy
  owned_by: [], stub_path: ""

Cause 2 - GetDesignation after DeleteDesignation, fixture datazone-update-designation-edits-user-created-designation, step task#12 (verdict mismatch, affected_count 1):
  expected_status 404, actual_status 200
  status: expected 404, got 200
  $.message: missing (expected 'Designation not found', got None)
  $headers.x-amzn-errortype: missing (expected the modeled error type - ResourceNotFoundException - got None)
  divergence_key: service=datazone|GetDesignation|status=404->200|keys=$.message,$headers.x-amzn-errortype,status
  owned_by: [], stub_path: ""

Model evidence (smithy_query, query=operation): UpdateDesignation -> PATCH /v2/domains/{domainIdentifier}/designations/{identifier}, 200, input name/description/policy/deletionProtection all optional, output carries the updated name/description/policy/lastUpdatedAt; GetDesignation -> GET /v2/domains/{domainIdentifier}/designations/{identifier}, @readonly, 200, errors include ResourceNotFoundException (httpError 404); DeleteDesignation -> DELETE /v2/domains/{domainIdentifier}/designations/{identifier}, success 204, empty output, @idempotent.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and look at the two GetDesignation clusters.
3. Manually, cause 1: create a V2 DataZone domain (wait AVAILABLE); POST /v2/domains/{domainId}/designations to create a USER_CREATED designation with a name, description 'original description' and a Cedar policy permitting Project::Action::"ManageMembership". PATCH /v2/domains/{domainId}/designations/{designationId} with a new name, description 'updated description' and a policy permitting Project::Action::"AllActions" (expect 200 echoing the new values). Then GET /v2/domains/{domainId}/designations/{designationId}. Observed: 200 with the ORIGINAL name, description and policy. Expected: 200 with the PATCHed name, description and policy and an advanced lastUpdatedAt.
4. Manually, cause 2: DELETE /v2/domains/{domainId}/designations/{designationId} (expect 204), then GET the same path. Observed: 200 with the full designation body, no x-amzn-errortype header. Expected: 404 with x-amzn-errortype: ResourceNotFoundException and message 'Designation not found'.
5. Re-replay both bundled bindings to confirm both causes are closed: datazone-update-designation-edits-user-created-designation#task#7 and datazone-update-designation-edits-user-created-designation#task#12.
