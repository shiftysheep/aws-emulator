Issue-Source: trace-sweep-divergence
Issue-Trace: config-conformance-pack-create-inspect-delete
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-conformance-pack-create-inspect-delete config-conformance-pack-update-in-place
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|DescribeConformancePackStatus|2xx->2xx|$.ConformancePackStatusDetails[*]
Issue-Key: config|DescribeConformancePackStatus|2xx->2xx|$
Issue-Key: config|DescribeConformancePackStatus|2xx->2xx|$.ConformancePackStatusDetails[*].ConformancePackState
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 8289d8e64d96430385ba8797c547fb6971947aa4

# config DescribeConformancePackStatus misreports deployment outcome: a failed create reads CREATE_COMPLETE and a redeploy reads UPDATE_*

> _Note: this issue was identified against the code base at commit `8289d8e64d96430385ba8797c547fb6971947aa4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConformancePackStatus

## Description
This issue bundles 2 net-new causes in the AWS Config emulator (both clusters the replay reports for this run with stub_path="" and owned_by=[]). They share one fault: the ConformancePackState projection that DescribeConformancePackStatus reads through reports a state the recorded Config wire never reports for that deployment, so a client's standard wait-for-pack loop (poll until CREATE_COMPLETE or CREATE_FAILED) reaches the wrong verdict or never terminates.

Cause 1 of 2 (fixture config-conformance-pack-create-inspect-delete, step task#3): a conformance-pack deployment the recording shows AWS could NOT perform is reported by the emulator as a completed creation.
AWS: recorded behavior only for which templates fail to deploy. HTTP 200; the pack's ConformancePackStatusDetail settles with ConformancePackState='CREATE_FAILED', carries ConformancePackStatusReason (the recording asserts the member is present and shaped, not its text) and carries NO StackArn, while still carrying ConformancePackName, ConformancePackId, ConformancePackArn, LastUpdateRequestedTime, LastUpdateCompletedTime and Type='CUSTOM'. Smithy (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): ConformancePackStatusDetail requires ConformancePackName/ConformancePackId/ConformancePackArn/ConformancePackState/LastUpdateRequestedTime; ConformancePackState is an enum including CREATE_FAILED; StackArn is optional and documented "Custom conformance packs populate this field"; ConformancePackStatusReason is documented "The reason of conformance pack creation failure". So a pack whose creation failed must report CREATE_FAILED with a reason and no stack.
Emulator: HTTP 200 but the same pack reads back ConformancePackState='CREATE_COMPLETE', with a minted CloudFormation StackArn and no ConformancePackStatusReason at all — i.e. the deployment is reported as having created the template's resources when the recorded service created none. The divergence is not the generated stack id or the timestamps (those are per-run values); it is the STATE, the presence of StackArn and the absence of ConformancePackStatusReason.
Hypothesis: the handler judges a deployment failed only for the conditions it enumerates — a declared rule PutConfigRule would refuse (state::unusable_config_rule), a Custom Lambda rule whose evaluator Lambda is unusable (state::unusable_rule_evaluator), a remediation PutRemediationConfigurations would refuse (state::unusable_remediation), a declared rule name that cannot be suffixed with the pack id (state::unnameable_conformance_pack_rule) and the Config-rules quota. The precondition this fixture's pack trips is outside that set; notably the request's DeliveryS3Bucket/DeliveryS3KeyPrefix are stored verbatim and never judged at all, so a delivery location Config cannot write conformance-pack templates to still settles the pack as a completed creation.
Why: a client gates on the pack's terminal state. Against AWS it sees CREATE_FAILED plus a reason and surfaces/retries the failure; against the emulator it sees CREATE_COMPLETE and a StackArn and proceeds as if the pack's Config rules exist, then finds nothing evaluating and no reason to report. A deployment that created nothing being reported as complete is a silent false success.
Fix: the PutConformancePack deployment path that decides failure_reason (and therefore stack_arn) and the ConformancePackEntry status projection DescribeConformancePackStatus reads — a deployment whose declared resources could not be created must settle CREATE_FAILED with ConformancePackStatusReason set and StackArn absent.
Traces: config-conformance-pack-create-inspect-delete#task#3.

Cause 2 of 2 (fixture config-conformance-pack-update-in-place, step teardown#4): a redeploy of an existing CUSTOM pack relabels its state as UPDATE_*, so the pack never returns to a creation terminal state.
AWS: recorded behavior only. After a second PutConformancePack for a pack that already exists (the documented idempotent redeploy/update), DescribeConformancePackStatus keeps reporting the pack's CREATION states — the recorded fixture's post-update poll waits for ConformancePackState in ['CREATE_COMPLETE','CREATE_FAILED'] and that predicate is satisfied against the recording — and signals that the re-requested workflow ran by advancing LastUpdateCompletedTime (modelled "Last time when conformation pack creation and update was successful"). Smithy: ConformancePackState does enumerate UPDATE_IN_PROGRESS/UPDATE_COMPLETE/UPDATE_FAILED, but the model only says which values the member MAY carry, not that the custom-pack redeploy path reaches them; the recording shows it does not.
Emulator: HTTP 200 with ConformancePackState='UPDATE_COMPLETE' (and 'UPDATE_IN_PROGRESS' for the settle span) and it stays there permanently, so the poll never satisfies its terminal set and the step is capped at its 180 s poll budget.
Why: every wait-for-pack-ready loop treats CREATE_COMPLETE/CREATE_FAILED as terminal and everything else as not-yet-settled. Against AWS such a loop terminates after an update; against the emulator it hangs forever, because the pack parks in a value the terminal set does not contain — so any teardown or tooling gated on pack readiness after re-putting a template deadlocks.
Fix: the per-entry deployment-kind flag written by the PutConformancePack handler and the state selection it feeds in ConformancePackEntry::state_at, which DescribeConformancePackStatus reads through: a redeploy of an existing CUSTOM pack must keep reporting the creation states and record its completion by advancing LastUpdateCompletedTime.
Note: the open behavioral issue 20261225T051914Z-config-conformance-pack-redeploy-reports-update-states-instead.md describes this same root cause from the behavioral corpus (check config.deploy-conformance-pack-duplicate-create-rejected); the replay reports this wire cluster with owned_by=[], i.e. that issue carries no replay key for this fixture step, so it is filed here with its wire binding. Open issue 20261222T204605Z-config-conformance-pack-rule-name-rewrite-and-padded.md covers unrelated conformance-pack causes (rule-name rewrite, remediation name admission) and does not cover either cause above.
Traces: config-conformance-pack-update-in-place#teardown#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true (/__admin/health answered 200 and the :43819 data listener accepts), 171 fixtures replayed, 774 steps, 758 passed, 15 mismatched, 1 errored, score 97.9%, 2 divergence clusters. Both clusters are config/DescribeConformancePackStatus and both carry stub_path="" and owned_by=[]; the other 14 failing steps are unimplemented-operation scaffolds already filed.

Cause 1 — config-conformance-pack-create-inspect-delete#task#3, DescribeConformancePackStatus, expected 200 / actual 200.
  divergence_key: service=config|DescribeConformancePackStatus|status=200->200|keys=$.ConformancePackStatusDetails[0]
  $.ConformancePackStatusDetails[0]: missing —
    expected {'ConformancePackArn': 'arn:aws:config:us-west-2:000000000000:conformance-pack/sim2real-probe-config-cfpack-7ca2ab66/conformance-pack-qdu3gnfho', 'ConformancePackId': 'conformance-pack-qdu3gnfho', 'ConformancePackName': 'sim2real-probe-config-cfpack-7ca2ab66', 'ConformancePackState': 'CREATE_FAILED', 'ConformancePackStatusReason': '<shaped-not-asserted>', 'LastUpdateCompletedTime': '<shaped-not-asserted>', 'LastUpdateRequestedTime': '<shaped-not-asserted>', 'Type': 'CUSTOM'}
    got {'ConformancePackName': 'sim2real-probe-config-cfpack-7ca2ab66', 'ConformancePackId': 'conformance-pack-qdu3gnfho', 'ConformancePackArn': 'arn:aws:config:us-west-2:000000000000:conformance-pack/sim2real-probe-config-cfpack-7ca2ab66/conformance-pack-qdu3gnfho', 'ConformancePackState': 'CREATE_COMPLETE', 'StackArn': 'arn:aws:cloudformation:us-west-2:000000000000:stack/awsconfigconforms-sim2real-probe-config-cfpack-7ca2ab66-conformance-pack-qdu3gnfho/bd0a4e79-3859-4a6f-8c61-30a35294405f', 'LastUpdateRequestedTime': 1798260235.791, 'LastUpdateCompletedTime': 1798260236.291, 'Type': 'CUSTOM'}
  The pack name, id and ARN agree; the asserted differences are ConformancePackState ('CREATE_FAILED' vs 'CREATE_COMPLETE'), the missing ConformancePackStatusReason and the StackArn the emulator adds where the recording has none. The reason text and the timestamps are '<shaped-not-asserted>' in the recording, so only their presence/shape is required; the stack id and the clock values are per-run values and are not the divergence.

Cause 2 — config-conformance-pack-update-in-place#teardown#4, DescribeConformancePackStatus, expected 200 / actual 200.
  divergence_key: service=config|DescribeConformancePackStatus|status=200->200|keys=$,$.ConformancePackStatusDetails[0].ConformancePackState
  $: poll capped at 180s
  $.ConformancePackStatusDetails[0].ConformancePackState: poll: not in ['CREATE_COMPLETE', 'CREATE_FAILED'] after 19 attempt(s) — got 'UPDATE_COMPLETE' (pack sim2real-probe-config-updatepack-ddaaa2fb / conformance-pack-lajrzkwlp), on every attempt.

Source of the behavior in this checkout:
  - services/service-com-amazonaws-configservice-starlingdoveservice/src/state/conformance_pack.rs lines 189-210: ConformancePackEntry::state_at selects the (UPDATE_IN_PROGRESS, UPDATE_FAILED, UPDATE_COMPLETE) triple whenever deployment_updates_the_pack is set, else the CREATE_* triple (cause 2).
  - same file lines 138-148: deployment_updates_the_pack is set from whether the pack was already in the store when the deployment was requested, i.e. by every second-and-later PutConformancePack for the same name (cause 2).
  - services/service-com-amazonaws-configservice-starlingdoveservice/src/ops/put_conformance_pack.rs lines 1411-1666: the complete set of conditions that set failure_reason (unusable_config_rule, unusable_rule_evaluator, unusable_remediation, unnameable_conformance_pack_rule, Config-rules quota); lines 1755-1763: StackArn is minted whenever failure_reason is None; lines 1274-1293 and 1771-1776: DeliveryS3Bucket/DeliveryS3KeyPrefix are only checked for mutual exclusion with Source and are otherwise stored unjudged (cause 1).
  - services/service-com-amazonaws-configservice-starlingdoveservice/src/state/conformance_pack.rs lines 100-137: StackArn is documented as absent and ConformancePackStatusReason as present exactly when failure_reason is set — the projection is right, what feeds it is not (cause 1).

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus); both clusters below report owned_by=[] and stub_path="".
3. Cause 1 — fixture config-conformance-pack-create-inspect-delete, step task#3: PutConformancePack for a new CUSTOM pack with the fixture's TemplateBody and delivery location (a deployment the recording shows Config could not perform), then poll DescribeConformancePackStatus(ConformancePackNames=[name]) until the deployment settles. Expected: ConformancePackStatusDetails[0].ConformancePackState == 'CREATE_FAILED', ConformancePackStatusReason present, and NO StackArn member. Actual: ConformancePackState == 'CREATE_COMPLETE' with a minted StackArn and no ConformancePackStatusReason.
4. Cause 2 — fixture config-conformance-pack-update-in-place, step teardown#4: PutConformancePack for a new pack and poll until CREATE_COMPLETE; then PutConformancePack again for the SAME name with a different TemplateBody and poll DescribeConformancePackStatus again. Expected: ConformancePackState stays in the creation terminal set ('CREATE_COMPLETE'/'CREATE_FAILED') with LastUpdateCompletedTime advanced. Actual: ConformancePackState becomes 'UPDATE_IN_PROGRESS' and then parks at 'UPDATE_COMPLETE' forever, so the poll is capped at its 180 s budget after 19 attempts.
