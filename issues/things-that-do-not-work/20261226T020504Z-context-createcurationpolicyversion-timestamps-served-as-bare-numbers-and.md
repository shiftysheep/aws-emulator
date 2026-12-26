Issue-Source: trace-sweep-divergence
Issue-Trace: context-curation-policy-association-absent-agent-context
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: context-curation-policy-association-absent-agent-context context-curation-policy-publish-and-delete context-curation-policy-draft-update-publish-delete
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context|CreateCurationPolicyVersion|2xx->2xx|$.createdAt
Issue-Key: context|CreateCurationPolicyVersion|2xx->2xx|$.updatedAt
Issue-Key: context|CreateCurationPolicyVersion|4xx->2xx|$.__type
Issue-Key: context|CreateCurationPolicyVersion|4xx->2xx|$.message
Issue-Key: context|CreateCurationPolicyVersion|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: ac02099c22a6abbb9be8f8500509e4f5959247fa

# context CreateCurationPolicyVersion: timestamps served as bare numbers and a stale revisionId publishes instead of ConflictException

> _Note: this issue was identified against the code base at commit `ac02099c22a6abbb9be8f8500509e4f5959247fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCurationPolicyVersion

## Description
Two net-new root causes on the com.amazonaws.context emulator's CreateCurationPolicyVersion operation, clustered from the 2 divergence clusters of wire corpus simparity-wire-aws-v1 that carry NO stub_path and NO owned_by marker (the run's other 8 context clusters are all marked owned by an open issue and are not re-filed here). Service wire identity: Smithy com.amazonaws.context#Context, protocols [rpcv2Cbor], sigv4Name context; under RPC v2 CBOR the operation's @http {POST /api/v1/curation-policies/{curationPolicyId}/versions, code 201} binding is INERT (model query reports httpBindingsInert: true), so a success is HTTP 200 — which this handler already does correctly (SUCCESS_STATUS = crate::state::WIRE_SUCCESS_STATUS).

The open issue 20261223T160722Z-context-curation-policy-lifecycle-7-causes-createcurationpolicy-answers.md covers the curation-policy surface at an earlier commit, when CreateCurationPolicyVersion was still a scaffold stub: its Issue-Key list names CreateCurationPolicy and GetCurationPolicy only, and the corpus did not mark either cluster below as owned by it. Cause 1 is the same serializer defect class as that issue's Cause 2 but on an operation it does not name; Cause 2 is a refusal that operation owes and that no open issue states.

Cause 1 of 2: CreateCurationPolicyVersion serves createdAt and updatedAt as bare numbers, not as timestamp values.
AWS: Smithy: CreateCurationPolicyVersionResponse.createdAt and .updatedAt both target smithy.api#Timestamp and are both @required (docs: createdAt "The date and time when the curation policy was created"; updatedAt "When the resource last changed. Equal to createdAt until the first update"). Under rpcv2Cbor a Timestamp is encoded as an RFC 8949 tag(1) epoch value, so a decoder reads a TIMESTAMP for these two members. The recording asserts the members' SHAPE (recorded as '<shaped-not-asserted>') rather than one run's instant, because the instant itself is a per-run value.
Emulator: the publish response serves both members as a plain CBOR floating-point number carrying a microsecond fraction (observed 1798250546.949515 / 1798250546.967694 — those instants are per-run values; the TYPE is the divergence), so each decodes as a number where the model declares a timestamp. The projection is crate::curation_policy_output! (services/service-com-amazonaws-context-context/src/state/curation_policies.rs:383-384) feeding crate::state::timestamp, the same path the already-filed CreateCurationPolicy/GetCurationPolicy timestamp divergence runs through. Hypothesis: the shared rpcv2Cbor serializer writes the DateTime as an untagged double instead of tag(1).
Why: a client decoding CreateCurationPolicyVersionResponse gets a number for a required timestamp member — SDK deserialization of the required member fails or yields a raw epoch double, and any code that formats createdAt/updatedAt as a date, or compares updatedAt to createdAt to detect the publish, breaks. The sub-second fraction also exposes precision AWS does not publish for these members.
Fix: the service's rpcv2Cbor timestamp serialization for the curation-policy output projection (crate::state::timestamp and the CBOR serializer it feeds, reached from curation_policy_output!) — emit a tagged epoch timestamp; CreateCurationPolicyVersion's output shape must be covered by the same fix as the other curation-policy readers.
Traces: context-curation-policy-association-absent-agent-context#task#2 (cluster also covers context-curation-policy-publish-and-delete#task#3).

Cause 2 of 2: a publish that presents a revisionId which is not the working copy's current one is accepted (HTTP 200, a version is minted) instead of being refused 409 ConflictException.
AWS: Smithy: CreateCurationPolicyVersionRequest.revisionId -> CurationPolicyRevision, @required, @length 1..64, @pattern ^[\x21-\x7E]+$, documented as "The revisionId of the working copy to publish, as last read. A working copy whose revision has since advanced is a ConflictException"; the operation models ConflictException with httpError 409 (required member message, plus resourceId/resourceType, resourceType value curation-policy). So after an UpdateCurationPolicy has advanced the working copy's revision, a publish still presenting the pre-update token is refused with HTTP 200->409 and __type com.amazonaws.context#ConflictException, message "Revision conflict on policy <curationPolicyId> (expected revisionId=<revisionId>)" — fixed text "Revision conflict on policy " and " (expected revisionId=" + ")", with the policy id taken from the request and the revisionId being the token the working copy currently carries (the value a fresh read returns; in the recorded instance it resolved to the revisionId the preceding GetCurationPolicy reported). No version is published.
Emulator: answers HTTP 200 with a full CreateCurationPolicyVersionResponse and mints the version; the response carries no __type and no message. The compare-and-set exists (services/service-com-amazonaws-context-context/src/ops/create_curation_policy_version.rs:256, `if record.revision_id != input.revision_id`) but never fires, because nothing in the emulator ever advances a working copy's revisionId: UpdateCurationPolicy's handle body is still `Err(crate::scaffolded::Scaffolded::not_implemented("UpdateCurationPolicy"))` (src/ops/update_curation_policy.rs:203), so a token the client read before an update is still byte-equal to the stored one and the stale publish succeeds. Separately, when that branch does fire its sentence is not AWS's: crate::state::curation_policy_revision_conflict (src/state/curation_policies.rs:324-337) formats "The revisionId <rev> doesn't match the current revision of curation policy <id>. Read the curation policy to get its current revisionId, and then retry the request." where AWS words it "Revision conflict on policy <id> (expected revisionId=<rev>)".
Why: optimistic concurrency on this resource does not work. A client that reads a policy, is beaten to the write by another writer, and then publishes is supposed to be told 409 and re-read; instead the emulator freezes an immutable version from a working copy the client never saw and reports success, so a lost update is published and enforced by every agent context associated with the policy. A client whose error handling branches on ConflictException never takes that branch, and one that matches AWS's refusal sentence would not match the emulator's even once the branch fires.
Fix: the CreateCurationPolicyVersion handler's revision gate plus the curation-policy state it compares against (src/state/curation_policies.rs): the working copy's revisionId must be re-minted by every write that changes it — primarily UpdateCurationPolicy, which must be implemented for the gate to be reachable (the open stub issue 20261223T124917Z-context-updatecurationpolicy-stub.md covers writing that operation, and the lifecycle issue's Cause 7 covers the read-back; neither states this 409) — and curation_policy_revision_conflict must carry AWS's sentence.
Traces: context-curation-policy-draft-update-publish-delete#task#5.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-c469649b659f4470993281b6b5ea8a1e-1798249634671): emulator_up true, /__admin/health 200, 9 fixtures replayed, 68 steps — 20 passed, 47 mismatched, 1 blocked, score 29.4%, 10 divergence clusters, all service `context`. Eight clusters carry an owned_by marker; the two below carry neither owned_by nor stub_path.

Cause 1 — fixture context-curation-policy-association-absent-agent-context, step task#2, CreateCurationPolicyVersion, verdict mismatch, status 200 expected and 200 observed, affected_count 2 (also context-curation-policy-publish-and-delete#task#3):
  $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1798250546.949515)
  $.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798250546.967694)
  divergence_key: service=context|CreateCurationPolicyVersion|status=200->200|keys=$.createdAt,$.updatedAt
  Code: crate::curation_policy_output! (services/service-com-amazonaws-context-context/src/state/curation_policies.rs:383-384) -> crate::state::timestamp. Model: CreateCurationPolicyVersionResponse.createdAt/.updatedAt -> smithy.api#Timestamp, both required.

Cause 2 — fixture context-curation-policy-draft-update-publish-delete, step task#5, CreateCurationPolicyVersion, verdict mismatch, affected_count 1:
  status: expected 409, got 200
  $.__type: missing (expected 'com.amazonaws.context#ConflictException', got None)
  $.message: missing (expected 'Revision conflict on policy pol-a85dc084dfa24896a0ef9d1483383c0e (expected revisionId=15913acb-9670-45eb-853c-5d68b6173947)', got None)
  divergence_key: service=context|CreateCurationPolicyVersion|status=409->200|keys=$.__type,$.message,status
  (the policy id and the revisionId in that sentence are per-run values filling the template; the fixed text is 'Revision conflict on policy ' / ' (expected revisionId=' / ')')
  Code: src/ops/create_curation_policy_version.rs:256 compares record.revision_id against input.revision_id, but src/ops/update_curation_policy.rs:203 is still the scaffold stub so no stored revisionId ever advances; src/state/curation_policies.rs:324-337 formats a different sentence than AWS's.
  Same-fixture context: step task#4 of this fixture (GetCurationPolicy still serving the un-updated description/policyDocument/revisionId) is reported as owned by 20261223T160722Z-context-curation-policy-lifecycle-7-causes-createcurationpolicy-answers.md and is NOT re-filed here.

Model evidence (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json): Context, protocols [rpcv2Cbor]; CreateCurationPolicyVersion errors ConflictException 409, ResourceNotFoundException 404, ServiceQuotaExceededException 402, AccessDeniedException 403, InternalServerException 500, ThrottlingException 429, ValidationException 400; @http code 201 with httpBindingsInert true; input revisionId required with the doc quoted above; ConflictException members message (required), resourceId, resourceType.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout; confirm /__admin/health answers 200.
2. Replay wire corpus simparity-wire-aws-v1 (replay_wire_corpus) — service `context`, fixtures context-curation-policy-association-absent-agent-context, context-curation-policy-publish-and-delete and context-curation-policy-draft-update-publish-delete.
3. Cause 1: CreateCurationPolicy a policy (rpcv2Cbor), then CreateCurationPolicyVersion with the revisionId that create reported. The response is HTTP 200 as it should be, but its required createdAt and updatedAt members decode as plain CBOR numbers with a microsecond fraction instead of tag(1) timestamps (fixture steps context-curation-policy-association-absent-agent-context#task#2 and context-curation-policy-publish-and-delete#task#3).
4. Cause 2: create a policy, read it with GetCurationPolicy and keep that revisionId, then change the working copy with UpdateCurationPolicy (which advances the revision on AWS), then CreateCurationPolicyVersion presenting the OLD revisionId. AWS refuses HTTP 409 ConflictException 'Revision conflict on policy <curationPolicyId> (expected revisionId=<current revisionId>)' and publishes nothing; the emulator answers HTTP 200 with the whole policy and mints a version, carrying no __type and no message (fixture step context-curation-policy-draft-update-publish-delete#task#5).
5. Re-replay both fixture steps after the fix to confirm the timestamp encoding and the 409 refusal.
