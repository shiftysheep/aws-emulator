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
Issue-Commit: 301a78aae877f6df74ffbe85360f648b90bc8c27

# drs CreateRecoveryPlan mints a new plan ARN instead of reporting the plan already created

> _Note: this issue was identified against the code base at commit `301a78aae877f6df74ffbe85360f648b90bc8c27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecoveryPlan

## Description
Cause 1 of 1: CreateRecoveryPlan answers 201 with a recoveryPlan whose recoveryPlanArn is a freshly minted plan ARN where the recorded service answers the SAME 201 with the ARN of the plan the fixture already holds for this create (the fixture's bound {{recovery_plan_arn}}). The plan's identity on the wire therefore differs from AWS's, while every other member of the returned RecoveryPlan (name, description, status, createdAt, updatedAt, tags) matches.

AWS: Smithy (services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/smithy-model/com-amazonaws-drs-elasticdisasterrecoveryservice.json) — CreateRecoveryPlan POST /CreateRecoveryPlan, success code 201, output member recoveryPlan (RecoveryPlan) required. RecoveryPlan.recoveryPlanArn targets StrictDRSARN, required, @length 20..2048, @pattern ^arn:aws(-[a-z0-9]+)*:drs:[a-z0-9-]+:[0-9]{12}:[a-zA-Z0-9_/.-]+$; the resource part of the Recovery Plan ARN is recovery-plan/{recoveryPlanID}, and RecoveryPlanID is @pattern ^plan-[0-9a-zA-Z]{17,59}$ (@length 22..64). CreateRecoveryPlanRequest.clientToken targets ClientIdempotencyToken and carries @idempotencyToken, i.e. the token names ONE create request; the operation also models ConflictException (409) for a create that conflicts with the current state of the target resource. Recorded behavior for this step: HTTP 201, body $.recoveryPlan.recoveryPlanArn equal to the plan ARN the fixture already bound for this plan — so at this step the service reports an EXISTING plan under its existing ARN rather than a second plan.

Emulator: HTTP 201 (status matches) with $.recoveryPlan.recoveryPlanArn = a newly minted ARN of the shape arn:aws:drs:<region>:<account>:recovery-plan/plan-<17 chars> (the replayed run produced arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-ySnwJGR0p5d6PIldq; the random id suffix, the region and the account are per-environment values and are NOT the requirement). The value is well-formed against StrictDRSARN and RecoveryPlanID — the defect is WHICH plan it names, not its syntax: the handler minted a new recoveryPlanID and derived a new ARN from it instead of answering with the plan that already exists for this create.

Hypothesis: the create at this step repeats a create the fixture already performed, so AWS answers it from the spent @idempotencyToken and reports the plan that token already minted, while the emulator's idempotency lookup finds nothing for that token (crate::state::recovery_plans::ComAmazonawsDrsElasticdisasterrecoveryserviceState::recovery_plan_created_with returns None — the token is scoped per-Region and matched against a TokenedCreate holding name/description/tags exactly as the earlier request stated them, so a repeat that the emulator reads as a different request, or one whose earlier create was not recorded under that token at all, falls through to the minting path) and mints a second plan instead. Neither the model nor the recording states this, so it is a hypothesis; the recorded fact is only that AWS answers this step with the already-bound plan ARN.

Why this matters: recoveryPlanArn is the key every other Recovery Plan operation addresses a plan by (GetRecoveryPlan, UpdateRecoveryPlan, DeleteRecoveryPlan, the tagging route and StartRecoveryPlanExecution all take recoveryPlanArn). A client that retries or replays its create — the exact case clientToken exists for — gets back a DIFFERENT ARN from the one it already holds, so it ends up with two plans where AWS has one, addresses whichever ARN it saw last, and leaks the other; a client that compares the returned ARN with the one it recorded concludes its plan changed identity, and a delete of the ARN it kept leaves the duplicate behind.

Fix: the CreateRecoveryPlan handler's plan-identity path — the idempotency decision in services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs (the recovery_plan_created_with lookup and the TokenedCreate equality that gates it) together with the id/ARN minting it falls through to, backed by crate::state::recovery_plans (arn(), recovery_plan_created_with(), TokenedCreate). A repeat of a create must report the plan that create already minted, under that plan's existing ARN, and must mint neither a new recoveryPlanID nor a second store entry.

## Evidence
Fixture drs-recovery-plan-lifecycle-and-tag-round-trip, step task#1, operation CreateRecoveryPlan (service drs).

verdict: mismatch
expected status: 201
actual status:   201
diverging path:  $.recoveryPlan.recoveryPlanArn

expected: {{recovery_plan_arn}}  (the plan ARN the fixture has already bound for this plan, from the recorded AWS response)
actual:   arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-ySnwJGR0p5d6PIldq  (a newly minted plan id; the id suffix, region and account are per-run/per-environment values, not part of the requirement)

replay divergence_key: service=drs|CreateRecoveryPlan|status=201->201|keys=$.recoveryPlan.recoveryPlanArn
affected: drs-recovery-plan-lifecycle-and-tag-round-trip#task#1 (cluster size 1)

No other member of the returned RecoveryPlan diverged, and no error was returned: the response is shape- and status-correct and names the wrong plan. No existing open issue covers drs (the open list holds only ds and ec2 issues).

## Steps to Reproduce
1. Boot the emulator from this checkout (cargo run -p aws-emulator-router) and point a DRS client at it.
2. Replay wire fixture drs-recovery-plan-lifecycle-and-tag-round-trip from trace set simparity-wire-aws-v1 and stop at step task#1.
3. By hand: call CreateRecoveryPlan with a name, a description, a tag set and an explicit clientToken, and note the returned recoveryPlan.recoveryPlanArn. Call CreateRecoveryPlan again with exactly the same clientToken and the same parameters.
4. Observe the second call answers 201 with a recoveryPlanArn naming a NEW plan id instead of the ARN the first call returned, and that ListRecoveryPlans now reports two plans. AWS answers the repeat with the first plan's ARN and holds one plan.
