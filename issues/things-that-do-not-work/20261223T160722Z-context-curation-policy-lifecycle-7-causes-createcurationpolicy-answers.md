Issue-Source: trace-sweep-divergence
Issue-Trace: context-curation-policy-association-absent-agent-context
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: context-curation-policy-association-absent-agent-context context-curation-policy-draft-update-publish-delete context-curation-policy-publish-and-delete context-curation-policy-tag-untag-lifecycle
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context|CreateCurationPolicy|2xx->2xx|$.createdAt
Issue-Key: context|CreateCurationPolicy|2xx->2xx|$.updatedAt
Issue-Key: context|CreateCurationPolicy|2xx->2xx|status
Issue-Key: context|GetCurationPolicy|2xx->2xx|$.createdAt
Issue-Key: context|GetCurationPolicy|2xx->2xx|$.updatedAt
Issue-Key: context|CreateCurationPolicy|4xx->2xx|$.__type
Issue-Key: context|CreateCurationPolicy|4xx->2xx|$.message
Issue-Key: context|CreateCurationPolicy|4xx->2xx|status
Issue-Key: context|GetCurationPolicy|2xx->2xx|$.description
Issue-Key: context|GetCurationPolicy|2xx->2xx|$.lastPublishedVersion
Issue-Key: context|GetCurationPolicy|2xx->2xx|$.policyDocument
Issue-Key: context|GetCurationPolicy|2xx->2xx|$.status
Issue-Key: context|GetCurationPolicy|4xx->4xx|$.message
Issue-Key: context|GetCurationPolicy|2xx->2xx|$.revisionId
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.arn
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.autoRejectAfterSeconds
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.createdAt
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.description
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.id
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.lastPublishedVersion
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.name
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.policyDocument
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.revisionId
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.status
Issue-Key: context|GetCurationPolicy|2xx->4xx|$.updatedAt
Issue-Key: context|GetCurationPolicy|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: d4f60929a313e80d7ca10f687f4d32fa2b8d0759

# context curation-policy lifecycle: 7 causes — CreateCurationPolicy answers 201, timestamp members are not timestamps, Cedar policyDocument is unvalidated, delete/publish/update never change the resource, and the version 404 is re-worded

> _Note: this issue was identified against the code base at commit `d4f60929a313e80d7ca10f687f4d32fa2b8d0759`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCurationPolicy

## Description
Seven independent root causes in the com.amazonaws.context emulator's curation-policy surface, clustered from the 9 divergence clusters the wire corpus simparity-wire-aws-v1 reported for service `context` (all 9 are accounted for below; none was marked as blocked by a scaffold stub or owned by an open issue). The only non-stub open context issue, 20261223T124917Z-context-2-net-new-causes-createconnection-s-clienttoken.md, covers CreateConnection's clientToken refusal wording and ConnectionMapping.connectionId ARN resolution — a different resource and different operations, so it covers none of these. Causes 6 and 7 name the open scaffold-stub issues 20261223T124917Z-context-createcurationpolicyversion-stub.md and 20261223T124917Z-context-updatecurationpolicy-stub.md, which the corpus did NOT mark as owning these read-side steps.

Service wire identity used throughout (Smithy: com.amazonaws.context#Context, version 2022-07-26, protocols: [rpcv2Cbor], sigv4Name context). Under Smithy RPC v2 CBOR every @http trait on an operation is INERT (the model query reports httpBindingsInert: true, reason "RPC protocol … @http/httpLabel/httpQuery/httpHeader are ignored on the wire"): dispatch is by target, the payload is a CBOR document in the body, and a successful response is HTTP 200.

Cause 1 of 7: CreateCurationPolicy answers HTTP 201 instead of 200.
AWS: Smithy: CreateCurationPolicy is bound to the rpcv2Cbor service Context; its @http {method: POST, uri: /api/v1/curation-policies, code: 201} binding is inert under that protocol, so AWS answers a successful CreateCurationPolicy with HTTP 200 and the CreateCurationPolicyResponse CBOR document in the body. The recorded response confirms status 200.
Emulator: answers 201 with the same body (`const SUCCESS_STATUS: u16 = 201u16;` in the generated Operation impl for CreateCurationPolicy), i.e. it takes the inert @http code literally as the wire status.
Why: a client or proxy that branches on the HTTP status — retry/throttle classifiers, SDK response-status assertions, recorded-contract tests, anything matching 200 for a successful RPC call — sees an unexpected 2xx; an rpcv2Cbor client is entitled to treat any non-200 success status as a protocol error.
Fix: the CreateCurationPolicy handler's success status (the operation's SUCCESS_STATUS constant in services/service-com-amazonaws-context-context/src/ops/create_curation_policy.rs) must be 200, since @http codes are inert for this protocol. Hypothesis: the same defect class is present on the other curation-policy writers whose @http code is not 200 — DeleteCurationPolicy declares SUCCESS_STATUS 204 (@http code 204) — but the corpus could not observe it because that operation is a stub (Cause 4), so only the CreateCurationPolicy status is grounded here.
Traces: context-curation-policy-association-absent-agent-context#task#1 (cluster also covers task#1 of context-curation-policy-draft-update-publish-delete, context-curation-policy-publish-and-delete and context-curation-policy-tag-untag-lifecycle).

Cause 2 of 7: createdAt and updatedAt are not served as timestamp values.
AWS: Smithy: CreateCurationPolicyResponse.createdAt / .updatedAt and GetCurationPolicyResponse.createdAt / .updatedAt target smithy.api#Timestamp and are both required (docs: createdAt "The date and time when the curation policy was created", updatedAt "When the resource last changed. Equal to createdAt until the first update"). Under rpcv2Cbor a Timestamp is encoded as an RFC 8949 tag(1) epoch value, so a decoder reads a TIMESTAMP for these members; the recording asserts the member's shape (recorded as <shaped-not-asserted>) rather than one run's instant.
Emulator: every read of a curation policy serves these two members as a bare CBOR floating-point number carrying microsecond fraction (observed 1798041744.003482, 1798041745.452605, 1798041747.769867 — those instants are per-run values, the TYPE is the divergence), so the member decodes as a plain number and fails the timestamp shape check on every curation-policy response in the corpus. Hypothesis: the rpcv2Cbor serializer writes the aws_smithy_types::DateTime produced by crate::state::timestamp (services/service-com-amazonaws-context-context/src/state.rs, DateTime::from_secs_f64) as an untagged double instead of tag(1).
Why: a client decoding the response gets a number where its generated model declares a timestamp — SDK deserialization of a required member fails or yields an epoch double, and any code formatting createdAt/updatedAt as a date breaks; the sub-second fraction also exposes precision AWS does not publish for these members.
Fix: the service's rpcv2Cbor timestamp serialization for curation-policy outputs — the shared projection crate::curation_policy_output!/crate::state::timestamp and the CBOR serializer it feeds; emit a tagged epoch timestamp.
Traces: context-curation-policy-publish-and-delete#task#2 (pure timestamp cluster); the same two members diverge inside the clusters of causes 1, 4, 6 and 7.

Cause 3 of 7: CreateCurationPolicy accepts a malformed Cedar policyDocument instead of refusing it.
AWS: Smithy: CreateCurationPolicy.policyDocument -> PolicyText, required, @length 1..5120, documented as "The policy's rules, as a Cedar policy document"; error ValidationException httpError 400 with required members message and reason. A policyDocument that is not a single well-formed static Cedar policy is refused 400 ValidationException with the recorded message "policyDocument must be a single well-formed static Cedar policy: unexpected end of input" — fixed text "policyDocument must be a single well-formed static Cedar policy: " followed by the Cedar parser's reason for THIS document (here "unexpected end of input"; a different malformation yields that malformation's reason). No policy is created.
Emulator: answers 201 (see Cause 1) and creates the policy; the response carries no __type and no message. The handler validates only autoRejectAfterSeconds (crate::state::auto_reject_after_seconds_rejection), the user-tag quota and the clientToken fingerprint — it never parses policyDocument, so any string of length 1..5120 is stored as a policy document.
Why: a client that relies on the service to reject an unparsable policy (a template-rendering bug, a truncated document) gets a successfully created curation policy whose document can never be enforced, and never sees the ValidationException its error handling is written for; the defect is silent until the policy is published.
Fix: CreateCurationPolicy's input validation in services/service-com-amazonaws-context-context/src/ops/create_curation_policy.rs — parse policyDocument as a single static Cedar policy before minting the record and return CreateCurationPolicyErrorModeled::ValidationException with AWS's sentence. The same check belongs on the UpdateCurationPolicy path once that operation is written.
Traces: context-curation-policy-publish-and-delete#task#5.

Cause 4 of 7: DeleteCurationPolicy is an unimplemented scaffold stub, so a deleted policy never reaches status DELETED.
AWS: Smithy: DeleteCurationPolicy (input curationPolicyId, errors ConflictException 409, ResourceNotFoundException 404, AccessDeniedException 403, ValidationException 400) deletes the policy, and CurationPolicyStatus documents DELETED as "The policy is deleted. Nothing enforces it, and only GetCurationPolicy still returns it." So after a successful delete, GetCurationPolicy on that id still answers 200 with status DELETED (a tombstone), rather than the pre-delete status.
Emulator: DeleteCurationPolicy's handle body is the scaffold's `Err(crate::scaffolded::Scaffolded::not_implemented("DeleteCurationPolicy"))` (services/service-com-amazonaws-context-context/src/ops/delete_curation_policy.rs) — it answers 501 and writes nothing, which is why the corpus reports one blocked step and why the read-back after the delete reports status DRAFT where AWS reports DELETED. Unlike the other unwritten curation-policy operations, DeleteCurationPolicy has NO open "unimplemented scaffold stub" issue (the filed stubs are CreateChangeSet, CreateCurationPolicyVersion, DeleteConnection, ExecuteSql, GetResourcePolicy, ListChangeSets, ListConnections, PutResourcePolicy, StartTask, UpdateConnection, UpdateCurationPolicy), so nothing covers it.
Why: every delete path of this resource fails — a client cannot delete a curation policy at all, and a client that polls GetCurationPolicy for the DELETED tombstone loops forever on DRAFT/ACTIVE.
Fix: implement the DeleteCurationPolicy handler over crate::state's curation-policy store: mark the stored record's status DELETED (keeping it readable by GetCurationPolicy), answer the empty DeleteCurationPolicyResponse with HTTP 200 (its @http code 204 is inert, see Cause 1), and refuse an unknown id with crate::state::not_found(RESOURCE_TYPE_CURATION_POLICY, ..).
Traces: context-curation-policy-draft-update-publish-delete#task#10 and context-curation-policy-publish-and-delete#task#7 (the second cluster also covers context-curation-policy-publish-and-delete#task#9).

Cause 5 of 7: the "no such version" ResourceNotFoundException message carries a trailing period AWS does not.
AWS: Smithy: GetCurationPolicy.version -> CurationPolicyVersion (@pattern ^(DRAFT|[1-9][0-9]{0,5})$), error ResourceNotFoundException httpError 404 with required message. For a well-formed version number the policy has never published, AWS's message is "Curation policy <curationPolicyId> has no version <version>" — fixed text "Curation policy ", " has no version " and NO terminating period; the two variable parts are the policy id from the request and the version from the request (recorded instance: policy pol-d6e4890a794f46cab55c5bc70a096107, version 2 — those are per-run values filling the template).
Emulator: same 404 and the same ResourceNotFoundException (resourceId/resourceType match), but the message ends with a period: "Curation policy pol-… has no version 2." — the format string in crate::state::curation_policy_version_not_found (services/service-com-amazonaws-context-context/src/state/curation_policies.rs, `"{} {curation_policy_id} has no version {version}."`).
Why: a client that matches, logs or asserts on AWS's refusal sentence for a missing policy version sees a sentence that differs from AWS's by its final character; message text is part of the error contract.
Fix: the message formatter curation_policy_version_not_found in the curation-policy state module — drop the trailing period.
Traces: context-curation-policy-draft-update-publish-delete#task#8.

Cause 6 of 7: publishing a curation policy is never reflected on the resource — it stays DRAFT, reports no lastPublishedVersion, keeps the draft revisionId, and version 1 is a 404.
AWS: Smithy: CurationPolicyStatus ACTIVE is "The policy has a published version, which the agent contexts associated with it enforce"; GetCurationPolicyResponse.lastPublishedVersion -> CurationPolicyVersionString (@pattern ^[1-9][0-9]{0,5}$) is "Newest published version. Absent until the policy's first version is created"; revisionId is the working copy's opaque token. So after the policy's first version is published, GetCurationPolicy (working copy) answers status ACTIVE, lastPublishedVersion "1" and the revisionId that publish established, and GetCurationPolicy?version=1 answers 200 with that immutable snapshot (the recorded step expects the full snapshot: id, arn, name, description, policyDocument, autoRejectAfterSeconds, lastPublishedVersion "1" and status ACTIVE).
Emulator: after the publish step the working-copy read still answers status DRAFT, omits lastPublishedVersion entirely and reports the create-time revisionId, and GetCurationPolicy?version=1 answers 404 with every output member absent. The store has the machinery (StoredCurationPolicy.versions, last_published_version(), at_version()) but nothing ever inserts a PublishedCurationPolicy, because CreateCurationPolicyVersion — the operation documented as the publisher ("The agent contexts associated with it enforce it once CreateCurationPolicyVersion publishes it") — is an unimplemented scaffold stub. The open issue 20261223T124917Z-context-createcurationpolicyversion-stub.md covers writing that operation; the corpus did not mark these GetCurationPolicy read-back steps as owned by it, and they are the read-side half of the behavior: the publish must also flip the record's status to ACTIVE, set lastPublishedVersion and make the numbered snapshot readable.
Why: the whole publish workflow is unobservable — a client cannot tell a published policy from a draft, cannot discover the newest version, and cannot read a published version at all, so anything gating enforcement on status ACTIVE or on lastPublishedVersion never proceeds.
Fix: the CreateCurationPolicyVersion handler plus the curation-policy state it writes (services/service-com-amazonaws-context-context/src/state/curation_policies.rs): insert the next PublishedCurationPolicy snapshot, set the record's status to ACTIVE and refresh revisionId/updatedAt, so working_copy() and at_version() project what GetCurationPolicy must report.
Traces: context-curation-policy-association-absent-agent-context#task#6 (cluster also covers context-curation-policy-publish-and-delete#task#4) and context-curation-policy-draft-update-publish-delete#task#7.

Cause 7 of 7: an update to a curation policy's working copy is never applied, so GetCurationPolicy keeps serving the created document.
AWS: Smithy: UpdateCurationPolicy (input curationPolicyId, required revisionId, optional name/description/policyDocument/autoRejectAfterSeconds; output the whole resource) edits the working copy when the revisionId still matches, and mints a new revisionId; GetCurationPolicyResponse.description/policyDocument/revisionId/updatedAt then report the edited copy (updatedAt's doc: "Equal to createdAt until the first update").
Emulator: after the update step, GetCurationPolicy still reports the create-time description and policyDocument and the create-time revisionId, and updatedAt still equals createdAt — because UpdateCurationPolicy's handle body is the scaffold stub. The open issue 20261223T124917Z-context-updatecurationpolicy-stub.md covers writing that operation; the corpus did not mark this read-back step as owned by it, and the read-side requirement recorded here is that the working copy a later GetCurationPolicy serves is the updated one.
Why: a client cannot edit a curation policy at all, and the read-back it uses to confirm an edit silently reports the old document — a policy change appears to have been made but nothing changed.
Fix: implement UpdateCurationPolicy over the curation-policy store (revisionId compare-and-set, member-wise patch, fresh revisionId, updatedAt bump), so working_copy() projects the edit; reuse the Cedar parse of Cause 3 for a replaced policyDocument.
Traces: context-curation-policy-draft-update-publish-delete#task#4.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-d7346692da4949888b598536b03a894c-1798040836397): emulator_up true, 9 fixtures replayed, 68 steps — 18 passed, 49 mismatched, 1 blocked, score 26.5%. All 9 divergence clusters belong to service `context` and all concern the curation-policy surface; none carries a stub_path or owned_by marker.

Cause 1 — context-curation-policy-association-absent-agent-context#task#1, CreateCurationPolicy, verdict mismatch, affected_count 4:
  status: expected 200, got 201
  (plus the Cause-2 timestamp members on the same response)
  Code: services/service-com-amazonaws-context-context/src/ops/create_curation_policy.rs:184 `const SUCCESS_STATUS: u16 = 201u16;`. Model: Context is rpcv2Cbor and the operation query reports httpBindingsInert true for its @http code 201.

Cause 2 — context-curation-policy-publish-and-delete#task#2, GetCurationPolicy, verdict mismatch (only these two keys diverge):
  $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1798041745.452605)
  $.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798041745.452605)
  Same two keys also diverge in the clusters at context-curation-policy-association-absent-agent-context#task#1 and #task#6, context-curation-policy-draft-update-publish-delete#task#4 and #task#10, and context-curation-policy-publish-and-delete#task#7.
  Code: crate::curation_policy_output! -> crate::state::timestamp (state.rs:597-602, DateTime::from_secs_f64).

Cause 3 — context-curation-policy-publish-and-delete#task#5, CreateCurationPolicy, verdict mismatch:
  status: expected 400, got 201
  $.__type: missing (expected 'com.amazonaws.context#ValidationException', got None)
  $.message: missing (expected 'policyDocument must be a single well-formed static Cedar policy: unexpected end of input', got None)
  Code: create_curation_policy.rs handle() validates autoRejectAfterSeconds, user-tag count and the clientToken fingerprint only; input.policy_document is stored verbatim at state.rs StoredCurationPolicy.policy_document.

Cause 4 — context-curation-policy-draft-update-publish-delete#task#10 and context-curation-policy-publish-and-delete#task#7 (the latter also covers #task#9), GetCurationPolicy after DeleteCurationPolicy:
  $.status: value_mismatch (expected 'DELETED', got 'DRAFT')
  $.lastPublishedVersion: missing (expected '1', got None)
  Code: services/service-com-amazonaws-context-context/src/ops/delete_curation_policy.rs:155 `Err(crate::scaffolded::Scaffolded::not_implemented("DeleteCurationPolicy"))` — the one blocked step of the run. No open issue names DeleteCurationPolicy.

Cause 5 — context-curation-policy-draft-update-publish-delete#task#8, GetCurationPolicy?version=2, 404 on both sides, only the message diverges:
  $.message: value_mismatch (expected 'Curation policy pol-d6e4890a794f46cab55c5bc70a096107 has no version 2', got 'Curation policy pol-d6e4890a794f46cab55c5bc70a096107 has no version 2.')
  Code: services/service-com-amazonaws-context-context/src/state/curation_policies.rs:240-252, format!("{} {curation_policy_id} has no version {version}.", ...).

Cause 6 — context-curation-policy-association-absent-agent-context#task#6 (also covers context-curation-policy-publish-and-delete#task#4), GetCurationPolicy after publish:
  $.status: value_mismatch (expected 'ACTIVE', got 'DRAFT')
  $.lastPublishedVersion: missing (expected '1', got None)
  $.revisionId: value_mismatch (expected '{{published_revision}}', got '463c089e-74e0-4eb2-85de-971da4f340cd')
  and context-curation-policy-draft-update-publish-delete#task#7, GetCurationPolicy?version=1:
  status: expected 200, got 404; every output member (arn, id, name, description, policyDocument, autoRejectAfterSeconds 86400, lastPublishedVersion '1', revisionId, status 'ACTIVE', createdAt, updatedAt) missing.
  Code: StoredCurationPolicy.versions is never written — CreateCurationPolicyVersion is a scaffold stub.

Cause 7 — context-curation-policy-draft-update-publish-delete#task#4, GetCurationPolicy after UpdateCurationPolicy:
  $.description: value_mismatch (expected 'holds every change set for review', got 'holds trace-analysis change sets for review')
  $.policyDocument: value_mismatch (expected the un-conditioned 'forbid ( principal, action == AWS::Context::Action::"PublishChangeSet", resource is AWS::Context::ChangeSet );', got the created document with its `when { resource has generatedBy && … }` clause still attached)
  $.revisionId: value_mismatch (expected '{{rev_updated}}', got '77d5ae19-56a4-426d-9771-de603b3d9ef2')
  Code: UpdateCurationPolicy's handle body is the scaffold stub.

Model evidence (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json): service Context, version 2022-07-26, protocols [rpcv2Cbor], sigv4Name context; CreateCurationPolicy @http code 201 with httpBindingsInert true; GetCurationPolicy @http code 200 (defaulted) with version -> CurationPolicyVersion @pattern ^(DRAFT|[1-9][0-9]{0,5})$; DeleteCurationPolicy @http code 204; CurationPolicyStatus values DRAFT|ACTIVE|DELETED with the quoted docs; lastPublishedVersion -> CurationPolicyVersionString @pattern ^[1-9][0-9]{0,5}$; createdAt/updatedAt -> smithy.api#Timestamp, both required; ValidationException httpError 400 (required message, reason); ResourceNotFoundException httpError 404 (required message, resourceId, resourceType).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout; confirm /__admin/health answers 200.
2. Replay wire corpus simparity-wire-aws-v1 (replay_wire_corpus) — service `context`, fixtures context-curation-policy-association-absent-agent-context, context-curation-policy-draft-update-publish-delete, context-curation-policy-publish-and-delete, context-curation-policy-tag-untag-lifecycle.
3. Cause 1 + Cause 2: send CreateCurationPolicy (rpcv2Cbor, name 3..63 chars, a well-formed Cedar policyDocument, autoRejectAfterSeconds 86400). The response is HTTP 201 instead of 200, and its createdAt/updatedAt decode as plain CBOR numbers with microsecond fraction instead of timestamps (fixture step context-curation-policy-association-absent-agent-context#task#1; the timestamp half alone at context-curation-policy-publish-and-delete#task#2).
4. Cause 3: send CreateCurationPolicy with a truncated/unparsable Cedar policyDocument. It is accepted (HTTP 201, policy created) instead of refused 400 ValidationException 'policyDocument must be a single well-formed static Cedar policy: unexpected end of input' (context-curation-policy-publish-and-delete#task#5).
5. Cause 4: call DeleteCurationPolicy on an existing policy — it answers 501 not-implemented; then GetCurationPolicy on the same id reports status DRAFT instead of the DELETED tombstone (context-curation-policy-draft-update-publish-delete#task#10, context-curation-policy-publish-and-delete#task#7 and #task#9).
6. Cause 5: call GetCurationPolicy with version=2 on a policy with fewer versions. The 404 ResourceNotFoundException message ends with a period: 'Curation policy <id> has no version 2.' instead of 'Curation policy <id> has no version 2' (context-curation-policy-draft-update-publish-delete#task#8).
7. Cause 6: publish the policy with CreateCurationPolicyVersion, then GetCurationPolicy (no version) — status is still DRAFT with no lastPublishedVersion and the draft revisionId — and GetCurationPolicy?version=1 — 404 instead of the published snapshot (context-curation-policy-association-absent-agent-context#task#6, context-curation-policy-publish-and-delete#task#4, context-curation-policy-draft-update-publish-delete#task#7).
8. Cause 7: call UpdateCurationPolicy with the current revisionId and a new description/policyDocument, then GetCurationPolicy — the created description, policyDocument and revisionId are still served and updatedAt still equals createdAt (context-curation-policy-draft-update-publish-delete#task#4).
