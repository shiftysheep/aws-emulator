Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.pause-hooks-sharing-a-stage-each-take-their-own-continue ecs__events__sqs.pause-hook-events-spent-hook-id-rejected-at-the-next-pause ecs__events__sqs.pause-hook-rollback-emits-hook-failed-and-keeps-the-first-revision ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling
Issue-Key: ecs__events__sqs.pause-hooks-sharing-a-stage-each-take-their-own-continue|_until#39|AssertionError|raise AssertionError(f"{what} did not happen within {budget:.0f}s; last read {value!r}")
Issue-Key: ecs__events__sqs.pause-hook-events-spent-hook-id-rejected-at-the-next-pause|_until#34|Timeout|time.sleep(2)
Issue-Key: ecs__events__sqs.pause-hook-rollback-emits-hook-failed-and-keeps-the-first-revision|drain#37|Timeout|return list(self.events.values())
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# ecs__events__sqs: deployment pause hooks never reach more than one pause and emit no HOOK_FAILED, and an unpullable image never raises a task configuration failure (2 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 2: ECS deployment pause hooks do not behave as independent, single-use pauses.
AWS: recorded behavior only. Two pause hooks declared on one deployment stage each pause the deployment and each take their own ContinueDeployment with its own hook id — the deployment pauses on BOTH hooks (two hook ids outstanding) before either continues; a hook id already spent is refused at the next pause; and a rollback raises a HOOK_FAILED deployment event and keeps the service on its first task-definition revision.
Emulator: only one hook id is ever outstanding ('the deployment pausing on both hooks did not happen within 5s; last read ["ecs-pause-00000001-0000-0000-0000-000000000001"]'), and the spent-hook-id and rollback scenarios never reach their observation at all (both killed at the 60 s cap), so no HOOK_FAILED event is ever seen.
Why: a deployment gated by two validation hooks on one stage deadlocks — the second hook is never offered — and a rollback produces no HOOK_FAILED event for the consumer that watches for it.
Failing checks: ecs__events__sqs.pause-hooks-sharing-a-stage-each-take-their-own-continue, ecs__events__sqs.pause-hook-events-spent-hook-id-rejected-at-the-next-pause, ecs__events__sqs.pause-hook-rollback-emits-hook-failed-and-keeps-the-first-revision

Cause 2 of 2: a task whose image cannot be pulled never produces the task configuration failure event the sibling rule must be withheld from.
AWS: recorded behavior only. A service whose task definition names an unpullable image raises an ECS task-configuration/stopped event for the failing task, which reaches the rule matching it and is withheld from the near-miss sibling rule.
Emulator: the scenario is killed at its 60 s budget with the failure event never raised, so neither the delivery nor the withholding can be observed.
Failing check: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling

Fix: cause 1 in the ECS deployment pause-hook state machine (per-hook pause accounting, hook-id single use, HOOK_FAILED emission on rollback); cause 2 in the task start/image-pull failure path and its event publisher.

Related open issue, which does NOT carry these checks' replay keys: 20261213T045041Z-ecs-events-sqs-no-ecs-deployment-state-change--r3.md.

Traces: the four failing checks named above.

## Evidence
Cause 1 — Expected two outstanding hook ids when two pause hooks share a stage, a refusal when a spent hook id is presented at the next pause, and a HOOK_FAILED event with the service kept on its first revision after rollback. Actual: AssertionError: the deployment pausing on both hooks did not happen within 5s; last read ['ecs-pause-00000001-0000-0000-0000-000000000001']; the other two checks fail with 'Check timed out after 60.0s'.
Cause 2 — Expected the unpullable-image task's configuration-failure event delivered to its own rule and withheld from the sibling. Actual: the check timed out: its process outlived its 60s budget and was killed.

## Steps to Reproduce
Cause 1: create a service with a deployment configuration declaring two pause hooks on one stage; update the service and list the outstanding hook ids (only one appears); continue with a spent hook id at the next pause; force a rollback and watch for HOOK_FAILED.
Cause 2: create a service whose task definition names a non-existent image, subscribe two rules (matching and near-miss) to queues, and watch for the task configuration failure event.
