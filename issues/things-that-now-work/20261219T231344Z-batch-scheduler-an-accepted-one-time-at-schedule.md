Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__scheduler.schedule-name-over-64-chars-rejected-while-64-char-name-tags-batch-policy
Issue-Key: batch__scheduler.schedule-name-over-64-chars-rejected-while-64-char-name-tags-batch-policy|run#26|AssertionError|raise AssertionError(f"the policy carries tags {seen!r}; both schedules never fired")
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 1b4fb046928a4428aeb52126daafd85f4d2f4452

# batch__scheduler: an accepted one-time at() schedule with the universal aws-sdk:batch:tagResource target never fires, so the Batch scheduling policy is never tagged

> _Note: this issue was identified against the code base at commit `1b4fb046928a4428aeb52126daafd85f4d2f4452`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
One net-new behavioral root cause grounded in the failing check of the simparity-behavioral-aws-v1 replay (batch__scheduler 0/1).

Cause 1 of 1 — an ENABLED one-time schedule is accepted but never invokes its universal target, so the target operation (batch:TagResource) is never called.

AWS: Smithy com.amazonaws.scheduler#CreateSchedule, POST /schedules/{Name}, success 200 {ScheduleArn}; required members ScheduleExpression, Target and FlexibleTimeWindow; Name is @length(min 1,max 64) @pattern ^[0-9a-zA-Z-_.]+$ and is unique only within its GroupName; modeled errors ValidationException (400), ConflictException (409), ResourceNotFoundException (404). The invocation side is recorded behavior only: a schedule created with State=ENABLED, ScheduleExpression at(<yyyy-mm-ddThh:mm:ss>), ScheduleExpressionTimezone=UTC and FlexibleTimeWindow {Mode: OFF} fires exactly once at that instant and invokes Target.Arn while assuming Target.RoleArn. When Target.Arn is a universal target of the form arn:aws:scheduler:::aws-sdk:<service>:<operation> — here arn:aws:scheduler:::aws-sdk:batch:tagResource — Scheduler calls that service operation with Target.Input as the request body, substituting the reserved template variable <aws.scheduler.schedule-arn> with the firing schedule's own ARN, arn:aws:scheduler:<region>:<account>:schedule/<groupName>/<scheduleName>. Two schedules carrying the SAME name in two different schedule groups are two distinct schedules and each fires under its own ARN.

Emulator: the control-plane half of the contract is honoured — the 64-character name is created, GetSchedule and ListSchedules report it in its group, a 65-character name is refused ValidationException and a duplicate name in the same group is refused ConflictException — but neither accepted schedule ever fires. The check polls batch ListTagsForResource on the scheduling policy the target would tag for up to 240 s and the policy still carries only the tags set at creation time (the single creation-time tag key), while the two keys the two schedules' Target.Input would add (one per schedule, each whose value is the substituted <aws.scheduler.schedule-arn>) never appear: AssertionError: the policy carries tags {'sim2real': 'schedule-name-rule'}; both schedules never fired.

Why: a client that uses EventBridge Scheduler to drive AWS API calls gets nothing done. The schedule is reported as ENABLED and existing, so there is no error to react to, yet the target operation is never invoked, the <aws.scheduler.schedule-arn> substitution is never observable, and the per-group identity of two same-named schedules cannot be distinguished by their effects. Any scheduled remediation/tagging/start-job workflow silently no-ops.

Fix: the scheduler crate's invocation engine — the timer that must make a one-time at() occurrence due and the universal-target (arn:aws:scheduler:::aws-sdk:<service>:<operation>) dispatcher that must assume Target.RoleArn, apply the reserved template variables to Target.Input, and call the named target operation — not the CreateSchedule validation, which is behaving correctly here.

Related but NOT covering this: open issues 20261219T173602Z-scheduler-sqs-an-accepted-one-time-at-schedule.md (plain SQS target never delivers) and 20261209T223752Z-iam-sagemaker-scheduler-sts-a-minimum-privilege-one.md (SageMakerPipelineParameters target never starts) describe the same family for other target kinds and other service headings; this check is attributed to batch__scheduler and exercises the aws-sdk:batch:tagResource universal target, so it carries its own replay key.

Traces: batch__scheduler.schedule-name-over-64-chars-rejected-while-64-char-name-tags-batch-policy.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout; batch__scheduler 0/1 passed.

Expected: within the 240 s the check allows, batch list-tags-for-resource on the scheduling policy returns the creation tag PLUS one key per fired schedule, each key's value being that schedule's ARN arn:aws:scheduler:<region>:<account>:schedule/<group>/<name> (the <aws.scheduler.schedule-arn> substitution).

Actual: the tag map never grows past its creation-time content — [mismatch] batch__scheduler.schedule-name-over-64-chars-rejected-while-64-char-name-tags-batch-policy, check_batch__scheduler_schedule_name_over_64_chars_rejected_while_64_char_name_tags_batch_policy.py line 212: AssertionError: the policy carries tags {'sim2real': 'schedule-name-rule'}; both schedules never fired.

The earlier assertions of the same check passed, so CreateSchedule's acceptance, its 64-character length refusal, its same-group ConflictException and ListSchedules are all correct; only the firing is missing.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. batch create-scheduling-policy --name <pol> and note its arn; create an IAM role trusted by scheduler.amazonaws.com allowing batch:TagResource on that arn.
3. scheduler create-schedule-group --name <g>.
4. scheduler create-schedule --name <64-char name> --group-name <g> --schedule-expression "at(<now+40s>)" --schedule-expression-timezone UTC --flexible-time-window Mode=OFF --state ENABLED --target '{"Arn":"arn:aws:scheduler:::aws-sdk:batch:tagResource","RoleArn":"<role arn>","Input":"{\"ResourceArn\":\"<pol arn>\",\"Tags\":{\"fired-a\":\"<aws.scheduler.schedule-arn>\"}}"}'.
5. Repeat step 4 with the same name in a second schedule group, using tag key fired-b.
6. Poll batch list-tags-for-resource --resource-arn <pol arn> -> only the creation tag is ever returned; AWS adds fired-a and fired-b, each valued with the firing schedule's own ARN.
7. Re-replay the check id in trace_ids.
