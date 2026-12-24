Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-threat-lifecycle
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-threat-lifecycle
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|ListThreats|2xx->2xx|$.threats[*].numericId
Issue-Key: securityagent|ListThreats|2xx->2xx|$.threats[*].severity
Issue-Key: securityagent|ListThreats|2xx->2xx|$.threats[*].status
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 3f2898e69a1ba806a0f4c4a22a91cb84da233adb

# securityagent ListThreats threat summaries omit the recorded numericId handle

> _Note: this issue was identified against the code base at commit `3f2898e69a1ba806a0f4c4a22a91cb84da233adb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListThreats

## Description
2 net-new causes, both in the securityagent ListThreats read path, both the same root fault: the threat summary the listing projects drops the service's `numericId` member. They are reported as two distinct replay clusters (two different steps of the same fixture), so BOTH must be closed.

No open securityagent issue covers them. 20261223T102615Z-securityagent-createthreat-batchgetthreats-omit-threat-identity-fields-and.md carries the SAME omission for CreateThreat and BatchGetThreats only (its replay keys are securityagent|CreateThreat|...|$.numericId and securityagent|BatchGetThreats|...|$.threats[*].numericId); the ListThreats projection is a third, separately-keyed path and is not named by it, and 20261222T143819Z-securityagent-listthreats-stub.md (the ListThreats scaffold stub) is resolved — ListThreats now answers 200, which is why this fidelity gap is visible for the first time.

Cause 1 of 2: ListThreats returns threat summaries without `numericId` (fixture securityagent-threat-lifecycle, step task#11).
AWS: recorded behavior only. The Smithy model's ThreatSummary (com.amazonaws.securityagent#ThreatSummary) declares only threatId/threatJobId/title/statement/severity/status/stride/createdBy/updatedBy/createdAt/updatedAt, and ListThreats declares no errors, but the recording shows the real service's 200 ListThreats body carries an additional `numericId` on every element of `threats` — the service-assigned short numeric handle for the threat, the same member the recording also shows on CreateThreat and BatchGetThreats. The recording asserts it shape-only ('<shaped-not-asserted>'), i.e. the requirement is that the member is PRESENT and carries the threat's own handle, not that it equals any particular recorded digits (a per-run assigned value is never part of the requirement).
Emulator: the 200 response omits it — replay reports `$.threats[0].numericId: missing (expected '<shaped-not-asserted>', got None)`. The HTTP status (200) and every other summary member match.
Why: a client that lists a job's threats to render or cross-reference them by their numeric handle reads null/undefined for every row, and cannot join a listed threat to the same threat read through BatchGetThreats or returned by CreateThreat (where AWS reports the same handle). Because the member is absent rather than null, SDK field access in strict clients fails outright instead of degrading.
Fix: the Threat-to-ThreatSummary projection used by the listing — `threat.summary()` as called from the page loop in services/service-com-amazonaws-securityagent-securityagent/src/ops/list_threats.rs, and the summary projection itself in services/service-com-amazonaws-securityagent-securityagent/src/state.rs, which must carry the numeric handle the threat record already needs for the create/read paths. The listing comment says each threat is "projected through the SAME record the batch read is answered from", so fixing the shared projection fixes both.
Traces: securityagent-threat-lifecycle#task#11.

Cause 2 of 2: the same omission on the post-update listing of the same job (fixture securityagent-threat-lifecycle, step task#13).
AWS: recorded behavior only, same member and same shape-only assertion as Cause 1 — `numericId` is present on each element of `threats` in the recorded 200 body, and a threat's handle does not change when the threat is updated.
Emulator: `$.threats[0].numericId: missing (expected '<shaped-not-asserted>', got None)` again, at the second listing of the job.
Why: the omission is not confined to a freshly created threat's first listing — it is unconditional in the projection, so no listing of any threat at any point in its lifecycle ever reports the handle.
Fix: same shared summary projection as Cause 1; this cause exists to make the second replay step part of this issue's verification set, because a fix that only special-cases one call path would leave it failing.
Traces: securityagent-threat-lifecycle#task#13.

Deliberately NOT filed here: the same task#13 cluster also reports `$.threats[0].severity` expected LOW got HIGH and `$.threats[0].status` expected DISMISSED got OPEN. Those are the downstream effect of UpdateThreat still being an unimplemented scaffold stub (services/service-com-amazonaws-securityagent-securityagent/src/ops/update_threat.rs still carries the `//! SCAFFOLDED, NOT IMPLEMENTED:` marker and returns 501 NotImplemented), so the fixture's earlier severity/status update never landed. That belongs to the UpdateThreat stub, not to the ListThreats projection, and those two assertions will keep failing on task#13 until the stub is implemented.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 25 fixtures, 250 steps, 206 passed, score 82.4%, emulator_up true, bootstrap_signal false. Service token `securityagent`, which get_bootstrap_status reports as stood up (its bootstrap issue is resolved). Neither cluster carries a stub_path or an owned_by, i.e. neither is blocked by an unimplemented operation nor claimed by an open issue.

Cause 1 — securityagent-threat-lifecycle#task#11, ListThreats, expected 200 / actual 200:
  $.threats[0].numericId: missing (expected '<shaped-not-asserted>', got None)

Cause 2 — securityagent-threat-lifecycle#task#13, ListThreats, expected 200 / actual 200:
  $.threats[0].numericId: missing (expected '<shaped-not-asserted>', got None)
  (also on this step, and excluded as the UpdateThreat 501-stub's downstream effect: $.threats[0].severity value_mismatch expected 'LOW' got 'HIGH'; $.threats[0].status value_mismatch expected 'DISMISSED' got 'OPEN')

Model evidence (services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json): ListThreats -> output ListThreatsOutput { threats: ThreatSummaryList, nextToken }, errors: [], http POST /ListThreats 200; ThreatSummary declares no `numericId` member — so the field is recorded behavior, asserted from the live recording rather than from the model, and is reported shape-only (its value is service-assigned per threat and is not itself a requirement).

Code evidence: services/service-com-amazonaws-securityagent-securityagent/src/ops/list_threats.rs builds the page with `threats.push(threat.summary())`, so every listed element comes from the shared summary projection in src/state.rs; that projection emits only the modeled ThreatSummary members.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it, and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture `securityagent-threat-lifecycle` step `task#11` — ListThreats for the threat job of the agent space the fixture set up, after CreateThreat. Inspect the 200 body: each element of `threats` lacks `numericId`.
3. Cause 2: replay the same fixture step `task#13` — the later ListThreats of the same job. `threats[0].numericId` is absent there too (the severity/status assertions on that step additionally fail because UpdateThreat is still a 501 scaffold stub).
4. Compare with CreateThreat/BatchGetThreats in the same fixture, where the recording shows the same handle — the emulator omits it on all three paths, and only the ListThreats paths are filed here.
5. To confirm a fix, re-replay securityagent-threat-lifecycle#task#11 AND securityagent-threat-lifecycle#task#13; both must report `numericId` on every listed threat. task#13's severity/status assertions remain failing until the separate UpdateThreat stub is implemented.
