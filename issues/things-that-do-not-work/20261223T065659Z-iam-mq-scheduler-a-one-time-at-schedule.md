Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target
Issue-Key: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target|run#21|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.mq#mq com.amazonaws.scheduler#AWSChronosService
Issue-Commit: d8816e3effbff3ceef13f45b77c6caaf498aefac

# iam__mq__scheduler: a one-time at() schedule kept after a refused UpdateSchedule never invokes its universal aws-sdk:mq:createTags target, so the MQ configuration is never tagged

> _Note: this issue was identified against the code base at commit `d8816e3effbff3ceef13f45b77c6caaf498aefac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
One net-new behavioral root cause grounded in the single failing check of the simparity-behavioral-aws-v1 replay (iam__mq__scheduler 0/1). It is the only failing check in the whole report that the replay marked neither "ALREADY FILED" nor "OWNED by" an open issue.

Cause 1 of 1 — an ENABLED one-time at() schedule whose Target.Arn is the universal target arn:aws:scheduler:::aws-sdk:mq:createTags is accepted, survives a correctly refused UpdateSchedule, and is then never invoked: the Amazon MQ CreateTags call the occurrence must make is never made, so the configuration never carries the scheduled tag.

AWS: Smithy com.amazonaws.scheduler#CreateSchedule / #UpdateSchedule (POST /schedules/{Name}, success 200 {ScheduleArn}); on both, ScheduleExpression, Target and FlexibleTimeWindow are **required** members and the refusal channel is ValidationException (HTTP 400) — UpdateSchedule is documented as a FULL REPLACE ("EventBridge Scheduler uses all values, including empty values, specified in the request and overrides the existing schedule"), so a REFUSED UpdateSchedule must leave the stored schedule exactly as the last accepted write left it. The universal-target half is recorded behavior only: a Target.Arn of the form arn:aws:scheduler:::aws-sdk:<sdkServiceId>:<operationInLowerCamelCase> names the API CALL itself, and at the occurrence Scheduler assumes Target.RoleArn and makes that call with Target.Input as the operation's own request body. For Target.Arn = arn:aws:scheduler:::aws-sdk:mq:createTags and Target.Input = {"ResourceArn":"<configuration arn>","Tags":{"scheduled-marker":"<value>"}} the occurrence calls Amazon MQ CreateTags, after which mq:ListTags on that configuration ARN reports the key "scheduled-marker" with the value the Input carried. The recording also fixes the refusal for re-pointing such a schedule at a read-only operation: UpdateSchedule with Target.Arn = arn:aws:scheduler:::aws-sdk:mq:listConfigurations answers ValidationException with the message "Invalid RequestJson provided. Reason listConfigurations API is not supported." — fixed text "Invalid RequestJson provided. Reason " + " API is not supported.", with the variable part being the operation name exactly as the request wrote it in the Target.Arn (here listConfigurations) — and the refused update must not move Target.Arn, Target.Input or ScheduleExpression.

Emulator: the sequence never completes. The replay reports the check as a mismatch with "Error: Check timed out after 60.0s", with no assertion having fired. The earlier assertions in the check are the refusal wording and the three preserved-target assertions, each of which raises immediately on divergence, so the run got past them and stalled in the final stage, which does nothing but poll mq:ListTags on the configuration ARN every 2s waiting for the occurrence to deliver the scheduled-marker tag. The emulator therefore never performs the kept schedule's occurrence: the mq:CreateTags call is never made and the configuration's tag map never grows past the tag set at CreateConfiguration time. For comparison, the sibling checks of this family are allowed to poll for 240s before asserting, so a 60s wall-clock kill on a schedule the emulator never fires is the emulator stalling the check, not the check outrunning its own waits.

Why: a client that drives AWS API calls from EventBridge Scheduler gets nothing done, and gets no error to react to. GetSchedule reports the schedule as present and ENABLED with the createTags target intact, the refused UpdateSchedule behaves correctly, and yet the target operation is never invoked — so a scheduled tagging/remediation workflow silently no-ops forever and a client waiting on the target's own service (mq:ListTags here) waits indefinitely instead of observing the effect.

Fix: the scheduler crate's invocation engine — the occurrence clock that must make a one-time at() instant due and the universal-target dispatcher that must assume Target.RoleArn and call the named <service>:<operation> with Target.Input as the request body. It is NOT the write-path validation: the UpdateSchedule refusal wording and the preservation of the stored target are already correct on this path.

Related but NOT covering this: the open issues 20261219T231344Z-batch-scheduler-an-accepted-one-time-at-schedule.md (aws-sdk:batch:tagResource universal target never fires), 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md (SQS targets of accepted one-time at() schedules never deliver) and 20261209T223752Z-iam-sagemaker-scheduler-sts-a-minimum-privilege-one.md (SageMakerPipelineParameters target never starts) describe the same family for other target services and other service headings; this check is listed under iam__mq__scheduler and exercises aws-sdk:mq:createTags behind a refused UpdateSchedule, so it carries its own replay key and is not covered by any of them.

Traces: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout; iam__mq__scheduler 0/1 passed. Report entry:

  #### [mismatch] iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target
  Error: Check timed out after 60.0s

Expected: after the refused UpdateSchedule, mq:ListTags on the configuration ARN returns the scheduled-marker key whose value is the marker the schedule's Target.Input carried, once the at() instant has passed (the check allows 200s for this).

Actual: the tag map never grows; the check never reaches its own assertion and is killed at 60s with no response pending from any single call other than the poll loop. No mq:CreateTags is ever performed for the occurrence.

Already-correct, as shown by the check getting past them: UpdateSchedule pointing the schedule at arn:aws:scheduler:::aws-sdk:mq:listConfigurations is refused ValidationException "Invalid RequestJson provided. Reason listConfigurations API is not supported." (the emulator composes exactly this sentence in services/service-com-amazonaws-scheduler-awschronosservice/src/state/universal_target.rs, fn unsupported_api, line 208, from INVALID_REQUEST_JSON at line 191), and the refused update leaves Target.Arn, Target.Input and ScheduleExpression untouched (services/service-com-amazonaws-scheduler-awschronosservice/src/ops/update_schedule.rs returns the ValidationException at lines 364-369 before the store is locked at line 451). The missing half is the occurrence itself, dispatched from services/service-com-amazonaws-scheduler-awschronosservice/src/state/invocation.rs (universal branch at lines 1081-1085, reached from drive_invocation_clock, called at update_schedule.rs line 509).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. mq create-configuration --engine-type ACTIVEMQ --name <cfg> ; note Id and Arn.
3. Create an IAM role trusted by scheduler.amazonaws.com (sts:AssumeRole) with an inline policy allowing mq:CreateTags on that configuration ARN; note its ARN.
4. scheduler create-schedule --name <sch> --schedule-expression "at(<now+75s>)" --schedule-expression-timezone UTC --flexible-time-window Mode=OFF --target '{"Arn":"arn:aws:scheduler:::aws-sdk:mq:createTags","RoleArn":"<role arn>","Input":"{\"ResourceArn\":\"<cfg arn>\",\"Tags\":{\"scheduled-marker\":\"<marker>\"}}"}'
5. scheduler get-schedule --name <sch> ; record ScheduleExpression and Target.
6. scheduler update-schedule --name <sch> with the same FlexibleTimeWindow/expression but Target.Arn "arn:aws:scheduler:::aws-sdk:mq:listConfigurations" and Input '{"MaxResults":5}' -> ValidationException "Invalid RequestJson provided. Reason listConfigurations API is not supported." (correct today).
7. scheduler get-schedule --name <sch> -> Target.Arn/Input/ScheduleExpression unchanged (correct today).
8. Poll mq list-tags --resource-arn <cfg arn> for 200s past the at() instant -> the scheduled-marker key never appears; AWS adds it when the kept schedule fires.
9. Re-replay the check id in trace_ids.
