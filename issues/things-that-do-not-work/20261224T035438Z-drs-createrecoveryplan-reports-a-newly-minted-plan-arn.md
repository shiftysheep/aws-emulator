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
Issue-Commit: 8818c36c7c7ca3c25bd0ffe728772382d4e2ac29

# drs CreateRecoveryPlan reports a newly minted plan ARN instead of the plan the same create already made

> _Note: this issue was identified against the code base at commit `8818c36c7c7ca3c25bd0ffe728772382d4e2ac29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecoveryPlan

## Description
Cause 1 of 1: CreateRecoveryPlan answers 201 with a freshly minted recoveryPlanArn where the recorded service answers the ARN of the Recovery Plan this same fixture had already established (the fixture's bound `recovery_plan_arn`). Fixture drs-recovery-plan-lifecycle-and-tag-round-trip, step task#1.

AWS: Smithy (services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/smithy-model/com-amazonaws-drs-elasticdisasterrecoveryservice.json): CreateRecoveryPlan POST /CreateRecoveryPlan, success 201, output member recoveryPlan (RecoveryPlan) required; RecoveryPlan$recoveryPlanArn required, target StrictDRSARN, @length 20..2048, @pattern ^arn:aws(-[a-z0-9]+)*:drs:[a-z0-9-]+:[0-9]{12}:[a-zA-Z0-9_/.-]+$; CreateRecoveryPlanRequest$clientToken is target ClientIdempotencyToken and carries @idempotencyToken; the operation models ConflictException (409) for a request that conflicts with the current state of the target resource. Because clientToken is modelled @idempotencyToken it identifies ONE create request, so a repeat of that request reports the plan that request already produced rather than a second plan. Recorded behavior for this step: HTTP 201 whose recoveryPlan.recoveryPlanArn is the ARN of the plan already bound for this fixture, i.e. the identity the plan keeps for the rest of the lifecycle — not a new one. The ARN's own form is the fixed text `arn:aws:drs:` + the Region the caller signed for + `:` + the 12-digit account + `:recovery-plan/` + the plan's RecoveryPlanID (^plan-[0-9a-zA-Z]{17,59}$); only that template is a requirement, never one run's Region, account or minted id.

Emulator: answers 201 with the right shape and status but a DIFFERENT recoveryPlanArn — a newly minted one of the form arn:aws:drs:<region>:<account>:recovery-plan/plan-<17 base-62 chars> (this run: 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-OOVF0mqtbSLeIkWFp', whose Region, account and minted id are per-run values and not themselves the defect). The replay reports exactly one diverging key at this step: $.recoveryPlan.recoveryPlanArn, value_mismatch (expected the fixture's bound recovery_plan_arn, got the newly minted ARN). Every other member of the 201 matched, and the step's status matched (201 -> 201).

Hypothesis: the create at this step repeats a create the fixture already performed (same clientToken, same name/description/tags), and the emulator's repeat-detection does not recognise it, so it mints a second plan and reports that one. The handler scopes both the idempotency-token reading and the name-uniqueness reading to the Region read off each stored plan's own ARN, so a repeat the emulator attributes to a different Region — or a repeat whose stored TokenedCreate is not judged equal to the incoming parameters — falls through to the mint path instead of reporting the existing plan or refusing with the modelled ConflictException.

Why: a client that retries CreateRecoveryPlan (the SDK auto-fills the @idempotencyToken clientToken precisely so a retry is safe) ends up with two Recovery Plans in the account and an ARN that is not the one it already holds. Because a plan is addressed by its ARN (GetRecoveryPlanRequest$recoveryPlanArn), every later Get/Update/Tag/Delete the client issues with the first ARN then acts on a different resource than the one the second create reported, and the tag round-trip and plan-count assertions a lifecycle workflow makes diverge from AWS for the rest of the session.

Fix: the CreateRecoveryPlan handler's repeat path and the store readings it rests on — services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs (the clientToken/TokenedCreate branch and the name-collision branch, before the id is minted) together with state::recovery_plan_created_with / state::recovery_plan_named and recovery_plans::arn_region in services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/state/recovery_plans.rs. A repeat of one create must report the stored plan's own ARN unchanged; a create that is a different request under a spent token must be the modelled ConflictException (409); neither may mint a second plan.

Traces: drs-recovery-plan-lifecycle-and-tag-round-trip#task#1 (CreateRecoveryPlan, verdict mismatch, divergence key service=drs|CreateRecoveryPlan|status=201->201|keys=$.recoveryPlan.recoveryPlanArn).

## Evidence
Replay of fixture 'drs-recovery-plan-lifecycle-and-tag-round-trip', step 'task#1', operation CreateRecoveryPlan, service drs:
- Expected status 201, actual status 201 (status matches).
- Diverging key: $.recoveryPlan.recoveryPlanArn — value_mismatch.
  Expected: the ARN already bound for this fixture's Recovery Plan (reported by the harness as the unresolved binding '{{recovery_plan_arn}}', i.e. the identity established earlier in the fixture).
  Actual:   'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-OOVF0mqtbSLeIkWFp' — a newly minted plan id, so a second plan rather than the one already created.
- No other key of the 201 body diverged; affected_count 1 (drs-recovery-plan-lifecycle-and-tag-round-trip#task#1).
- Emulator was up for the whole replay (/__admin/health 200, data listener accepting); 117/140 steps passed, so this is not a bootstrap or transport failure.
- Model constraints the actual value does satisfy: StrictDRSARN pattern and RecoveryPlanID ^plan-[0-9a-zA-Z]{17,59}$ — the ARN is well formed, it just names the wrong plan.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture 'drs-recovery-plan-lifecycle-and-tag-round-trip' and let it run through its task phase.
3. Equivalently, by hand against the drs endpoint: POST /CreateRecoveryPlan with a name, description, tags and an explicit clientToken, signed for one Region; note recoveryPlan.recoveryPlanArn in the 201.
4. POST /CreateRecoveryPlan again with the SAME clientToken and the same name, description and tags, signed for the same Region.
5. Observe the second call answers 201 with a different recoveryPlanArn (a second plan id) instead of reporting the plan the first call minted; ListRecoveryPlans then shows two plans. AWS reports the first plan's ARN unchanged (or refuses with ConflictException 409 if the parameters differ under that spent token).
