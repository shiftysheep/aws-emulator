Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-threat-lifecycle
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-threat-lifecycle
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|CreateThreat|2xx->2xx|$.agentInstanceId
Issue-Key: securityagent|CreateThreat|2xx->2xx|$.agentSpaceId
Issue-Key: securityagent|CreateThreat|2xx->2xx|$.mitigationIds
Issue-Key: securityagent|CreateThreat|2xx->2xx|$.numericId
Issue-Key: securityagent|BatchGetThreats|2xx->2xx|$.threats[*].agentInstanceId
Issue-Key: securityagent|BatchGetThreats|2xx->2xx|$.threats[*].agentSpaceId
Issue-Key: securityagent|BatchGetThreats|2xx->2xx|$.threats[*].comments
Issue-Key: securityagent|BatchGetThreats|2xx->2xx|$.threats[*].mitigationIds
Issue-Key: securityagent|BatchGetThreats|2xx->2xx|$.threats[*].numericId
Issue-Key: securityagent|BatchGetThreats|2xx->2xx|$.threats[*].severity
Issue-Key: securityagent|BatchGetThreats|2xx->2xx|$.threats[*].status
Issue-Key: securityagent|CreateThreat|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: e02f2a7c8c9ed017e2e69ca39b68f55ceea06f4a

# securityagent CreateThreat/BatchGetThreats omit threat identity fields and misword unknown-threat-job 404

> _Note: this issue was identified against the code base at commit `e02f2a7c8c9ed017e2e69ca39b68f55ceea06f4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateThreat

## Description
3 net-new causes in the securityagent Threat resource (threat creation, threat reads, and the unknown-threat-job refusal). All three are in the CreateThreat / BatchGetThreats handlers of the securityagent service crate. None of them is covered by the open securityagent issues: 20261215T091425Z-securityagent-threat-model-responses-omit-ownerid-agentinstanceid-scopedocs.md and 20261220T193131Z-securityagent-threat-model-update-path-skips-servicerole-validation.md are about the THREAT MODEL resource (CreateThreatModel / UpdateThreatModel / BatchGetThreatModels), not about Threat objects, and 20261222T143819Z-securityagent-listthreats-stub.md covers only the ListThreats stub.

Cause 1 of 3 — CreateThreat response omits the threat's identity and linkage fields (fixture securityagent-threat-lifecycle, step task#10).
AWS: recorded behavior only. The public Smithy model's CreateThreatOutput (com.amazonaws.securityagent#CreateThreatOutput) does not declare them, but the recording shows the real service's CreateThreat 200 response additionally carries `numericId` (a shape-only assertion: a service-assigned numeric handle for the threat), `mitigationIds` (an array, empty when the new threat has no mitigations yet), `agentInstanceId` and `agentSpaceId` (both echoing the agent space the threat was created in — i.e. the request's `agentSpaceId`). The recording asserts the first as shape-only and the others by value derived from the request/state, not as fixed literals.
Emulator: the 200 response omits all four members — `$.numericId`, `$.mitigationIds`, `$.agentInstanceId`, `$.agentSpaceId` all come back absent (replay: "missing (expected ..., got None)").
Why: a client that creates a threat and then correlates it back to its agent space, renders its numeric handle, or iterates its mitigation list reads null/undefined where AWS always supplies a value; the empty `mitigationIds` array in particular makes list iteration throw instead of iterating zero times.
Fix: the CreateThreat handler's output construction / serializer (services/service-com-amazonaws-securityagent-securityagent/src/ops/create_threat.rs) and the Threat record held in the service state, which must retain the agent space / agent instance id and an (initially empty) mitigation id list at creation time.
Traces: securityagent-threat-lifecycle#task#10.

Cause 2 of 3 — BatchGetThreats returns the same threat with those identity fields omitted (fixture securityagent-threat-lifecycle, step task#14).
AWS: recorded behavior only; same four members as Cause 1, here nested under each element of `threats`. The recording expects `$.threats[0].numericId` (shape-only), `$.threats[0].mitigationIds` (empty array), `$.threats[0].agentInstanceId` and `$.threats[0].agentSpaceId` (the agent space the threat belongs to).
Emulator: the 200 BatchGetThreats response omits `$.threats[0].numericId`, `$.threats[0].mitigationIds`, `$.threats[0].agentInstanceId` and `$.threats[0].agentSpaceId`.
Why: the read path and the create path disagree with AWS in the same way, so no client can recover the threat's numeric handle, its agent-space linkage or its mitigation list from either operation — a read-after-write round trip loses fields AWS always returns.
Fix: the Threat-to-wire projection shared by the read path (services/service-com-amazonaws-securityagent-securityagent/src/ops/batch_get_threats.rs), fed by the state change in Cause 1 so the create and read paths emit the same member set.
Note on what is NOT filed here: the same replay step also reports `$.threats[0].severity` HIGH vs LOW, `$.threats[0].status` OPEN vs DISMISSED and a missing `$.threats[0].comments`. Those are the downstream effect of UpdateThreat being an unimplemented scaffold stub (src/ops/update_threat.rs still carries the "SCAFFOLDED, NOT IMPLEMENTED" marker and returns 501 NotImplemented), so the earlier update in the fixture never landed. That is the stub's gap, not a Threat-serializer defect, and is deliberately excluded from this issue.
Traces: securityagent-threat-lifecycle#task#14.

Cause 3 of 3 — CreateThreat against an unknown threat job refuses with the wrong message text (fixture securityagent-threat-lifecycle, step task#16).
AWS: recorded behavior only; the model declares no errors for CreateThreat (com.amazonaws.securityagent#CreateThreat, errors: []). The recording shows HTTP 404 with the message body `Threat job not found` — the whole string is fixed text for this error class, with no variable parts interpolated from the request (the unknown threatJobId is not echoed).
Emulator: answers HTTP 404 (status matches) but with the message `Threat model job not found` — it names the threat MODEL job resource instead of the threat job resource.
Why: clients and test suites that match on the service's error text for an unknown threat job (the standard way to distinguish "bad job id" from other 404s on this API, which models no typed error) do not match, and the wording misattributes the failure to the threat-model-job resource, sending operators to look at the wrong object.
Fix: the not-found refusal in the CreateThreat handler's threat-job lookup (services/service-com-amazonaws-securityagent-securityagent/src/ops/create_threat.rs) — it is reusing the threat-model-job not-found message instead of the threat-job one.
Traces: securityagent-threat-lifecycle#task#16.

## Evidence
Replay of trace set simparity-wire-aws-v1 (25 fixtures, 250 steps, score 82.4%), service token `securityagent`, which get_bootstrap_status reports bootstrapped.

Cause 1 — securityagent-threat-lifecycle#task#10, CreateThreat, expected 200 / actual 200:
  $.numericId: missing (expected '<shaped-not-asserted>', got None)
  $.mitigationIds: missing (expected [], got None)
  $.agentInstanceId: missing (expected 'as-...' [the request's agent space], got None)
  $.agentSpaceId: missing (expected 'as-...' [the request's agent space], got None)

Cause 2 — securityagent-threat-lifecycle#task#14, BatchGetThreats, expected 200 / actual 200:
  $.threats[0].numericId: missing (expected '<shaped-not-asserted>', got None)
  $.threats[0].mitigationIds: missing (expected [], got None)
  $.threats[0].agentInstanceId: missing (expected 'as-...', got None)
  $.threats[0].agentSpaceId: missing (expected 'as-...', got None)
  (also reported on this step, and excluded as the UpdateThreat 501-stub's downstream effect: severity expected LOW got HIGH; status expected DISMISSED got OPEN; comments missing)

Cause 3 — securityagent-threat-lifecycle#task#16, CreateThreat with an unknown threat job, expected 404 / actual 404:
  $.message: value_mismatch (expected 'Threat job not found', got 'Threat model job not found')

Smithy evidence (services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json): CreateThreatOutput and the Threat structure declare none of numericId/mitigationIds/agentInstanceId/agentSpaceId, and CreateThreat declares errors: [] — so the four fields and the 404 message are recorded behavior, asserted from the live recording rather than from the model.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture `securityagent-threat-lifecycle` step `task#10` — CreateThreat for an existing threat job in an agent space. Inspect the 200 body: numericId, mitigationIds, agentInstanceId and agentSpaceId are absent.
3. Cause 2: replay the same fixture step `task#14` — BatchGetThreats for that threat id in the same agent space. Inspect `threats[0]`: the same four members are absent.
4. Cause 3: replay the same fixture step `task#16` — CreateThreat with a threatJobId that does not exist. The response is 404 with message 'Threat model job not found' instead of AWS's 'Threat job not found'.
5. Re-replay securityagent-threat-lifecycle#task#10, #task#14 and #task#16 to confirm a fix; task#14's severity/status/comments assertions will keep failing until the separate UpdateThreat scaffold stub is implemented.
