Issue-Source: trace-sweep-divergence
Issue-Trace: drs-recovery-plan-lifecycle-and-tag-round-trip
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: drs-recovery-plan-lifecycle-and-tag-round-trip
Issue-Shape-Id: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Key: drs|CreateRecoveryPlan|2xx->2xx|$.recoveryPlan.recoveryPlanArn
Issue-Finder-Service: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Trace-Services: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Commit: 65f9840d127f127052b583d54e90442f09c744a6

# drs CreateRecoveryPlan answers 201 with a recoveryPlanArn that diverges from the plan ARN the lifecycle fixture binds

> _Note: this issue was identified against the code base at commit `65f9840d127f127052b583d54e90442f09c744a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecoveryPlan

## Description
Cause 1 of 1: CreateRecoveryPlan reports a `recoveryPlan.recoveryPlanArn` that is not the Recovery Plan ARN the recorded lifecycle binds for the plan created at that step. Everything else about the response agrees with the recording - the status (201), and every other member of `RecoveryPlan` (`name`, `description`, `status`, `createdAt`, `updatedAt`, `tags`) - so the whole divergence is confined to the one member a client afterwards addresses the plan by.

AWS: Smithy (services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/smithy-model/com-amazonaws-drs-elasticdisasterrecoveryservice.json): `CreateRecoveryPlan` POST /CreateRecoveryPlan, success code 201, output `CreateRecoveryPlanResponse$recoveryPlan` (required) of shape `RecoveryPlan`, whose `recoveryPlanArn` is required, targets `StrictDRSARN` (@length 20..2048, @pattern `^arn:aws(-[a-z0-9]+)*:drs:[a-z0-9-]+:[0-9]{12}:[a-zA-Z0-9_/.-]+$`) and is documented only as "The ARN of the Recovery Plan". The id it carries is `RecoveryPlanID` (@pattern `^plan-[0-9a-zA-Z]{17,59}$`, @length 22..64). The model states the ARN's grammar but not its resource path, so beyond the pattern this is recorded behavior only: the recording's ARN is the handle every later step of the lifecycle (Get/Update/Tag/Untag/Delete) addresses the plan by, and the recorded create reports an ARN whose partition, service (`drs`), Region (the Region the create was signed for), 12-digit account and `recovery-plan/<recoveryPlanID>` resource path are the ones that lifecycle then resolves.

Emulator: the replayed step answers 201 but `$.recoveryPlan.recoveryPlanArn` comes back as `arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-PP9v37knZp0ekyYLe`, which the comparator reports as `value_mismatch` against the ARN the fixture holds for this plan (`{{recovery_plan_arn}}`, the fixture's binding for that plan's ARN). No other key of the step diverges, and no error is returned. The ARN is composed in `services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/state/recovery_plans.rs:191` (`arn(region, id)` = `engine::emulator_arn("drs", region, "recovery-plan/" + id)`) from the Region read at `services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs:177` and the id minted at `src/ops/create_recovery_plan.rs:258`.

Why: `recoveryPlanArn` is the only handle DRS gives a client for a plan - `GetRecoveryPlan`, `UpdateRecoveryPlan`, `DeleteRecoveryPlan` and the tagging route all take it, and `RecoveryPlanID` appears nowhere in the create's response. A client that stores the ARN the create reported, or that compares the ARN a create returned against the one a repeat of that create (same `clientToken`, which is modelled `@idempotencyToken`) returns, sees a plan handle other than the one the recorded service hands back for the same lifecycle, so plan identity does not round-trip the way the recording shows.

Hypothesis (not stated by the model or the recording): the diverging part is the ARN's composition rather than the opaque id - either the Region segment (the ARN carries the Region `request_region` derives rather than the Region the create was signed for), the account segment, or the plan the create reports at all (a create repeating a spent `clientToken` must report the plan that token already minted rather than minting a second one; `src/ops/create_recovery_plan.rs:208-220` scopes that lookup per-Region, so a repeat read as being in another Region mints a fresh plan with a fresh ARN). A fixer should replay the fixture and compare the ARN the create reports against the ARN the rest of the lifecycle resolves, segment by segment, rather than compare the opaque `plan-` suffix, which is minted and is not itself a requirement.

Fix: `CreateRecoveryPlan`'s handler and the state helper that composes the plan ARN - `services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs` (the Region read and the idempotent-repeat lookup) and `services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/state/recovery_plans.rs` (`arn`). Nothing in the serializer is implicated: the member is present, typed and correctly named.

Traces: drs-recovery-plan-lifecycle-and-tag-round-trip#task#1 (the only step in the cluster).

## Evidence
Replay cluster `service=drs|CreateRecoveryPlan|status=201->201|keys=$.recoveryPlan.recoveryPlanArn` (verdict: mismatch, affected_count 1).

Expected status 201 / actual status 201 - the statuses agree.
Expected body member `$.recoveryPlan.recoveryPlanArn`: the plan ARN the fixture binds for this plan (`{{recovery_plan_arn}}`).
Actual body member `$.recoveryPlan.recoveryPlanArn`: `arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-PP9v37knZp0ekyYLe`.
Detail verbatim: `$.recoveryPlan.recoveryPlanArn: value_mismatch (expected '{{recovery_plan_arn}}', got 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-PP9v37knZp0ekyYLe')`.

Fixed vs variable parts of that value: fixed text is `arn:aws:drs:`, the `:` separators and the resource prefix `recovery-plan/`; variable parts taken from the request/state are the partition, the Region the create was signed for, the 12-digit account of the emulated environment and the minted `RecoveryPlanID` (`plan-` + 17 base-62 characters). The minted suffix itself is a per-run value and is NOT the requirement - the requirement is that the create reports the ARN the rest of the plan's lifecycle resolves to the same plan.

No other key of the step diverged; the remaining steps of the fixture passed.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus `simparity-wire-aws-v1`.
2. Replay fixture `drs-recovery-plan-lifecycle-and-tag-round-trip`, step `task#1` (POST /CreateRecoveryPlan).
3. Compare `$.recoveryPlan.recoveryPlanArn` in the 201 response against the plan ARN the fixture binds for this plan, segment by segment (partition / service / Region / account / `recovery-plan/<id>`), ignoring the opaque minted id suffix.
4. Observe the comparator's `value_mismatch` on `$.recoveryPlan.recoveryPlanArn` while the status and every other member of `recoveryPlan` match.
