Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-threat-lifecycle
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-threat-lifecycle
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|UpdateThreat|2xx->2xx|$.agentInstanceId
Issue-Key: securityagent|UpdateThreat|2xx->2xx|$.agentSpaceId
Issue-Key: securityagent|UpdateThreat|2xx->2xx|$.mitigationIds
Issue-Key: securityagent|UpdateThreat|2xx->2xx|$.numericId
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 5777dc8bafc1e084932efd095b43e495681c0561

# securityagent UpdateThreat response omits the threat identity and linkage fields

> _Note: this issue was identified against the code base at commit `5777dc8bafc1e084932efd095b43e495681c0561`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateThreat

## Description
1 net-new cause in the securityagent Threat resource: the UpdateThreat write path returns a threat projection that is missing the identity/linkage members AWS always returns. This is NOT covered by any open securityagent issue. 20261223T102615Z-securityagent-createthreat-batchgetthreats-omit-threat-identity-fields-and.md covers the SAME four members, but only on CreateThreat and BatchGetThreats — at the time it was written UpdateThreat was still an unimplemented scaffold stub answering 501, so its own output projection was never exercised and is not named by that issue's replay pointer (Issue-Step task#10, trace ids securityagent-threat-lifecycle only, keys scoped to CreateThreat/BatchGetThreats). UpdateThreat now answers 200 and diverges on its own step (task#12), so it needs its own gated fix. 20261215T091425Z-securityagent-threat-model-responses-omit-ownerid-agentinstanceid-scopedocs.md and 20261220T193131Z-securityagent-threat-model-update-path-skips-servicerole-validation.md are about the THREAT MODEL resource (CreateThreatModel/UpdateThreatModel/BatchGetThreatModels), not about Threat objects.

Cause 1 of 1 — UpdateThreat 200 response omits numericId, mitigationIds, agentInstanceId and agentSpaceId (fixture securityagent-threat-lifecycle, step task#12).
AWS: recorded behavior only. Smithy: com.amazonaws.securityagent#UpdateThreat declares errors: [], http POST /UpdateThreat code 200, and its output shape UpdateThreatOutput declares none of these four members — so the model says nothing about them and the requirement comes from the recording. The recording of the real service's UpdateThreat 200 response additionally carries `numericId` (shape-only assertion: the service-assigned numeric handle of the threat being updated, which is stable across the update), `mitigationIds` (an array — empty when the threat has no mitigations linked), `agentInstanceId` and `agentSpaceId` (both echoing the agent space the threat belongs to, i.e. the request's `agentSpaceId`). These are values taken from the request and from the stored threat, never fixed literals: the recorded `as-…` ids are one run's agent space filling the template.
Emulator: UpdateThreat answers 200 (status matches) but the body omits all four members — `$.numericId`, `$.mitigationIds`, `$.agentInstanceId`, `$.agentSpaceId` all come back absent (replay: "missing (expected …, got None)"). The rest of the updated threat (title, status, severity, comments, timestamps) serializes correctly, so this is a member-set gap in the update path's projection, not a failed update.
Why: a client that updates a threat and uses the response as the fresh representation — the normal pattern for this API, since the update response is the post-update state — reads null/undefined for the threat's numeric handle and loses its agent-space linkage, so it cannot correlate the updated threat back to its agent space without a second read. The absent `mitigationIds` is worse than an empty array: iteration over it throws instead of iterating zero times. The update path also disagrees with whatever CreateThreat/BatchGetThreats return once those are fixed, so the same threat is shaped differently depending on which operation produced it.
Fix: the UpdateThreat handler's output construction / serializer in the securityagent service crate (the op module for UpdateThreat), which must project the stored threat's numeric handle, its agent instance / agent space linkage and its (possibly empty) mitigation id list onto the response, using the same Threat-to-wire projection as the create and batch-read paths rather than a narrower one.
Traces: securityagent-threat-lifecycle#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 25 fixtures, 250 steps, 207 passed, score 82.8%, emulator_up true, bootstrap_signal false. Service token `securityagent`, which get_bootstrap_status reports bootstrapped (pending list is empty).

Cause 1 — fixture securityagent-threat-lifecycle, step task#12, operation UpdateThreat, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1:
  $.numericId: missing (expected '<shaped-not-asserted>', got None)
  $.mitigationIds: missing (expected [], got None)
  $.agentInstanceId: missing (expected 'as-5d53d3ff-6244-4803-9104-c7e81fffcf07' — the request's agentSpaceId for that run, got None)
  $.agentSpaceId: missing (expected 'as-5d53d3ff-6244-4803-9104-c7e81fffcf07' — same, got None)
Divergence key: service=securityagent|UpdateThreat|status=200->200|keys=$.agentInstanceId,$.agentSpaceId,$.mitigationIds,$.numericId
The `as-…` values above are one run's generated agent-space id, not a requirement: the requirement is that both members echo the agent space of the threat named in the request.

Smithy evidence (services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json): UpdateThreat input requires threatId + agentSpaceId; UpdateThreatOutput declares threatId, threatJobId, title, statement, severity, status, comments, stride, threatSource, prerequisites, threatAction, threatImpact, impactedGoal, impactedAssets, anchor, evidence, recommendation, createdBy, updatedBy, createdAt, updatedAt — and none of numericId/mitigationIds/agentInstanceId/agentSpaceId. UpdateThreat declares errors: []. Hence "recorded behavior only" for the four members.

The emulator's UpdateThreat is implemented (services/service-com-amazonaws-securityagent-securityagent/src/ops/update_threat.rs is no longer a 501 scaffold stub), so the divergence is a live projection gap and not a stub-blocked step.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture `securityagent-threat-lifecycle` up to step `task#12`: the fixture creates an agent space and a threat job, calls CreateThreat (task#10), then UpdateThreat (task#12) changing the threat's status/severity/comments.
3. Inspect the UpdateThreat 200 body: `numericId`, `mitigationIds`, `agentInstanceId` and `agentSpaceId` are absent, where the recording has the numeric handle, an (empty) mitigation id array, and both id members echoing the request's agentSpaceId.
4. Re-replay securityagent-threat-lifecycle#task#12 to confirm a fix: all four members must be present on the UpdateThreat response, with agentInstanceId/agentSpaceId equal to the agentSpaceId sent in the request and mitigationIds an array (empty when nothing is linked).
