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
Issue-Key: context|CreateCurationPolicyVersion|2xx->2xx|$.createdAt
Issue-Key: context|CreateCurationPolicyVersion|2xx->2xx|$.updatedAt
Issue-Key: context|GetCurationPolicy|2xx->2xx|$.createdAt
Issue-Key: context|GetCurationPolicy|2xx->2xx|$.updatedAt
Issue-Key: context|UpdateCurationPolicy|2xx->2xx|$.createdAt
Issue-Key: context|UpdateCurationPolicy|2xx->2xx|$.updatedAt
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: b9ff771aea950db31d33d4c997ab84681314ecca

# context curation-policy timestamps are served as bare CBOR numbers on every projection of the resource (4 causes)

> _Note: this issue was identified against the code base at commit `b9ff771aea950db31d33d4c997ab84681314ecca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCurationPolicy

## Description
Four net-new divergence clusters of wire corpus simparity-wire-aws-v1, all on service `context` (Smithy com.amazonaws.context#Context, version 2022-07-26, protocols [rpcv2Cbor], sigv4Name context), all carrying NO stub_path and NO owned_by marker. Every one of them is the SAME observable fault on a different operation: the required `createdAt` and `updatedAt` members of the curation-policy resource decode as plain CBOR numbers instead of timestamp values. They are filed together because they share one serialization site, but they are FOUR separate causes: four distinct operations, four distinct output shapes, four distinct fixture steps, and a fixer must confirm all four before submitting.

The run's other three context clusters (CreateChangeSet task#1, ListChangeSets task#3, CreateChangeSet task#5) are marked owned by the open issue 20261227T173705Z-context-change-set-refusals-are-emulator-worded-missing.md and are NOT re-filed here.

What does NOT cover these: the issue 20261226T020504Z-context-createcurationpolicyversion-timestamps-served-as-bare-numbers-and.md (Cause 1) and 20261223T160722Z-context-curation-policy-lifecycle-7-causes-createcurationpolicy-answers.md (Cause 2) both stated this defect class, but BOTH are RESOLVED — a resolved issue never covers a failure, and the corpus still reports the fault on all four operations, so it is either incompletely fixed or regressed. The open issue 20261227T040906Z-context-3-net-new-causes-on-the-curation.md Cause 3 is about the RESOLUTION of these instants (whole-second truncation pinning updatedAt to createdAt) and explicitly disclaims the ENCODING; the replayed values now carry a sub-second fraction, so that truncation is gone and only the encoding defect remains. No open issue states it.

Cause 1 of 4: CreateCurationPolicy serves createdAt and updatedAt as bare numbers, not as timestamp values.
AWS: Smithy: CreateCurationPolicyResponse.createdAt and .updatedAt both target smithy.api#Timestamp and are both @required (createdAt documented "The date and time when the curation policy was created"; updatedAt documented "When the resource last changed. Equal to createdAt until the first update."). The service speaks rpcv2Cbor only, and RPC v2 CBOR encodes a Timestamp as an RFC 8949 tag(1) epoch value, so a conforming decoder reads a TIMESTAMP for these two members. The recording asserts the members' SHAPE (recorded as '<shaped-not-asserted>') rather than one run's instant, because the instant itself is a per-run value and is not a requirement.
Emulator: HTTP 200 with the whole policy (status, id, arn, name, revisionId, status and policyDocument all agree), but createdAt and updatedAt are each a plain CBOR floating-point number carrying a sub-second fraction (observed 1798429785.6882 for both; that instant is a per-run value — the TYPE is the divergence).
Why: a client decoding CreateCurationPolicyResponse gets a number where the model declares a required timestamp, so SDK deserialization of a required member fails or yields a raw epoch double; any caller that formats createdAt as a date, or stores it as an instant, breaks on the create path — the first call of the resource's whole lifecycle.
Fix: the service's rpcv2Cbor response serializer for Timestamp members, reached from the curation-policy output projection (crate::curation_policy_output! -> crate::state::timestamp) — emit a tag(1) epoch timestamp rather than an untagged number. The projection itself hands a well-formed aws_smithy_types::DateTime to the serializer, so nothing in the handler or the state needs to change. Hypothesis: the CBOR writer treats a DateTime as a double and omits the tag.
Traces: context-curation-policy-association-absent-agent-context#task#1 (cluster of 4; also context-curation-policy-draft-update-publish-delete#task#1, context-curation-policy-publish-and-delete#task#1, context-curation-policy-tag-untag-lifecycle#task#1).

Cause 2 of 4: CreateCurationPolicyVersion serves createdAt and updatedAt as bare numbers.
AWS: Smithy: CreateCurationPolicyVersionResponse.createdAt and .updatedAt both target smithy.api#Timestamp, both @required, same docs as Cause 1; under rpcv2Cbor both are tag(1) epoch values. The @http {POST /api/v1/curation-policies/{curationPolicyId}/versions, code 201} binding is INERT under an RPC protocol (model query reports httpBindingsInert: true), so a success is HTTP 200 — which the handler already gets right. The recording asserts the members' shape, not one run's instant.
Emulator: HTTP 200 with the published version's projection, but createdAt and updatedAt are plain CBOR numbers with a sub-second fraction (observed createdAt 1798429785.6882, updatedAt 1798429785.705724 — per-run values).
Why: a client that detects the publish by comparing updatedAt to createdAt, or that reads either member as an instant, gets numbers for required timestamp members on the publish response; the version the client just froze cannot be dated.
Fix: the same rpcv2Cbor Timestamp serialization as Cause 1, applied to CreateCurationPolicyVersionResponse — this output shape must be covered by the one fix, which is exactly what the resolved 20261226T020504Z issue claimed and the corpus shows is not true of this checkout.
Traces: context-curation-policy-association-absent-agent-context#task#2 (cluster of 3; also context-curation-policy-draft-update-publish-delete#task#6, context-curation-policy-publish-and-delete#task#3).

Cause 3 of 4: GetCurationPolicy serves createdAt and updatedAt as bare numbers on every read, of a DRAFT working copy and of a published version alike.
AWS: Smithy: GetCurationPolicyResponse.createdAt and .updatedAt both target smithy.api#Timestamp and are both @required; the read is @readonly and its `version` input selects DRAFT or a published version number, so the same two timestamp members are served for either. Under rpcv2Cbor each is a tag(1) epoch value. The recording asserts their shape, not one run's instant.
Emulator: HTTP 200 with the correct policy body, but both members are plain CBOR numbers carrying a sub-second fraction (observed createdAt 1798429785.6882, updatedAt 1798429785.705724 — per-run values).
Why: this is the read every client uses to reconcile its view of a curation policy, and it is the widest cluster in the run (8 affected steps across three fixtures, covering DRAFT reads, post-publish reads and post-delete reads). A caller polling GetCurationPolicy to see whether a policy changed, or rendering its creation date, gets a number for a required timestamp member on every single read.
Fix: the same rpcv2Cbor Timestamp serialization as Cause 1, applied to GetCurationPolicyResponse.
Traces: context-curation-policy-association-absent-agent-context#task#6 (cluster of 8; also context-curation-policy-draft-update-publish-delete#task#4, #task#7, #task#10, context-curation-policy-publish-and-delete#task#2, #task#4, #task#7, #task#9).

Cause 4 of 4: UpdateCurationPolicy serves createdAt and updatedAt as bare numbers on the write it just performed.
AWS: Smithy: UpdateCurationPolicyResponse.createdAt and .updatedAt both target smithy.api#Timestamp and are both @required, with updatedAt documented "When the resource last changed. Equal to createdAt until the first update." — the member a caller is meant to read precisely on this response to learn when its edit landed. Under rpcv2Cbor each is a tag(1) epoch value. The recording asserts their shape, not one run's instant.
Emulator: HTTP 200 with the edited working copy, but both members are plain CBOR numbers with a sub-second fraction (observed createdAt 1798429789.82093, updatedAt 1798429789.83938 — per-run values; note updatedAt IS strictly greater than createdAt here, so the whole-second truncation reported by the open behavioral issue 20261227T040906Z Cause 3 is no longer present and only the encoding diverges).
Why: the update response is the one place AWS tells a client the instant of its own write; a number there means a caller cannot record, compare or display when the change took effect, and SDK deserialization of a required timestamp member fails.
Fix: the same rpcv2Cbor Timestamp serialization as Cause 1, applied to UpdateCurationPolicyResponse.
Traces: context-curation-policy-draft-update-publish-delete#task#2 (cluster of 1).

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health answered 200 and the :40003 data listener accepts), 9 fixtures replayed, 68 steps — 31 passed, 37 mismatched, 0 errored, 0 blocked, score 45.6%, 7 divergence clusters, all service `context`. Three clusters carry an owned_by marker (20261227T173705Z-context-change-set-refusals-are-emulator-worded-missing.md) and were skipped; the four below carry neither owned_by nor stub_path.

Cause 1 — fixture context-curation-policy-association-absent-agent-context, step task#1, CreateCurationPolicy, verdict mismatch, expected_status 200 / actual_status 200, affected_count 4:
  $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1798429785.6882)
  $.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798429785.6882)
  divergence_key: service=context|CreateCurationPolicy|status=200->200|keys=$.createdAt,$.updatedAt
  affected: context-curation-policy-association-absent-agent-context#task#1, context-curation-policy-draft-update-publish-delete#task#1, context-curation-policy-publish-and-delete#task#1, context-curation-policy-tag-untag-lifecycle#task#1

Cause 2 — fixture context-curation-policy-association-absent-agent-context, step task#2, CreateCurationPolicyVersion, verdict mismatch, expected_status 200 / actual_status 200, affected_count 3:
  $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1798429785.6882)
  $.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798429785.705724)
  divergence_key: service=context|CreateCurationPolicyVersion|status=200->200|keys=$.createdAt,$.updatedAt
  affected: context-curation-policy-association-absent-agent-context#task#2, context-curation-policy-draft-update-publish-delete#task#6, context-curation-policy-publish-and-delete#task#3

Cause 3 — fixture context-curation-policy-association-absent-agent-context, step task#6, GetCurationPolicy, verdict mismatch, expected_status 200 / actual_status 200, affected_count 8:
  $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1798429785.6882)
  $.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798429785.705724)
  divergence_key: service=context|GetCurationPolicy|status=200->200|keys=$.createdAt,$.updatedAt
  affected: context-curation-policy-association-absent-agent-context#task#6, context-curation-policy-draft-update-publish-delete#task#4, #task#7, #task#10, context-curation-policy-publish-and-delete#task#2, #task#4, #task#7, #task#9

Cause 4 — fixture context-curation-policy-draft-update-publish-delete, step task#2, UpdateCurationPolicy, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1:
  $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1798429789.82093)
  $.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798429789.83938)
  divergence_key: service=context|UpdateCurationPolicy|status=200->200|keys=$.createdAt,$.updatedAt

All observed epoch values above are per-run instants that merely fill the emulator's template; the requirement asserted by the corpus is the member's TYPE, not any one value.

Code: the projection is crate::curation_policy_output! at services/service-com-amazonaws-context-context/src/state/curation_policies.rs:609-610 (`created_at: $crate::state::timestamp(reported.created_at)`, `updated_at: $crate::state::timestamp(reported.updated_at)`), feeding crate::state::timestamp at services/service-com-amazonaws-context-context/src/state.rs:799-801, which returns `::aws_smithy_types::DateTime::from(at)` — a well-formed DateTime at full clock resolution. The divergence is therefore downstream of the projection, in the rpcv2Cbor response serializer that writes that DateTime onto the wire as an untagged number instead of an RFC 8949 tag(1) epoch timestamp. The same macro projects all four output shapes (CreateCurationPolicyResponse, CreateCurationPolicyVersionResponse, GetCurationPolicyResponse, UpdateCurationPolicyResponse), which is why one serializer fix must close all four causes.

Model evidence (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json, queried with smithy_query): service Context, version 2022-07-26, protocols [rpcv2Cbor], protocol_config rpcv2Cbor http [http/1.1], sigv4Name context, authSchemes [sigv4]. CreateCurationPolicyResponse / CreateCurationPolicyVersionResponse / GetCurationPolicyResponse / UpdateCurationPolicyResponse each declare createdAt and updatedAt as @required members targeting smithy.api#Timestamp (prelude timestamp, no @timestampFormat override anywhere, so the protocol's own default applies). CreateCurationPolicyResponse.updatedAt doc: "When the resource last changed. Equal to createdAt until the first update." The @http bindings on all four operations are reported httpBindingsInert: true (RPC protocol), which is why the recorded success status is 200 and not the modeled 201.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from this checkout; confirm /__admin/health answers 200 and the data listener accepts.
2. Replay wire corpus simparity-wire-aws-v1 (replay_wire_corpus) — service `context`, fixtures context-curation-policy-association-absent-agent-context, context-curation-policy-draft-update-publish-delete, context-curation-policy-publish-and-delete and context-curation-policy-tag-untag-lifecycle.
3. Cause 1: send CreateCurationPolicy over rpcv2Cbor (name, policyDocument). The response is HTTP 200 as it should be, but decode its body: createdAt and updatedAt are untagged CBOR numbers, not tag(1) timestamps (fixture step context-curation-policy-association-absent-agent-context#task#1; also reproduces at context-curation-policy-draft-update-publish-delete#task#1, context-curation-policy-publish-and-delete#task#1 and context-curation-policy-tag-untag-lifecycle#task#1).
4. Cause 2: CreateCurationPolicyVersion with the revisionId the create reported. Decode the response — both required timestamp members are again untagged numbers (context-curation-policy-association-absent-agent-context#task#2; also #task#6 of context-curation-policy-draft-update-publish-delete and #task#3 of context-curation-policy-publish-and-delete).
5. Cause 3: GetCurationPolicy the same policy, with and without `version`. Every read serves createdAt/updatedAt as untagged numbers (context-curation-policy-association-absent-agent-context#task#6 and the seven other steps in that cluster).
6. Cause 4: UpdateCurationPolicy the working copy with its current revisionId. The update response reports createdAt/updatedAt as untagged numbers (context-curation-policy-draft-update-publish-delete#task#2).
7. Re-replay ALL FOUR fixture steps named above after the fix — one serializer change should close all four, but the corpus shows that a fix verified on CreateCurationPolicyVersion alone (issue 20261226T020504Z, now resolved) left the other three operations diverging, so confirm each operation's step individually.
