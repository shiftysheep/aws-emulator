Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target
Issue-Key: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target|run#21|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.mq#mq com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 2fed39c199a1d099e644d03ac878a5121f865c7f

# iam__mq__scheduler: the universal aws-sdk:mq:createTags target of a schedule kept after a refused UpdateSchedule never fires, so the check reaches no verdict

> _Note: this issue was identified against the code base at commit `2fed39c199a1d099e644d03ac878a5121f865c7f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSchedule

## Description
Cause 1 of 1: a one-time at() schedule whose Target.Arn is the universal target arn:aws:scheduler:::aws-sdk:mq:createTags is accepted, survives a refused UpdateSchedule unchanged, and then never performs the mq:CreateTags call when it becomes due — the configuration's tags never acquire the scheduled marker, and the harness kills the check at its 60.0s budget while it is still polling mq:ListTags. Failing check id: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target.

AWS: Smithy (scheduler): UpdateSchedule is PUT /schedules/{Name} with required ScheduleExpression, Target and FlexibleTimeWindow, returns 200 with ScheduleArn, and models ValidationException (client, httpError 400) among its errors. For a universal (aws-sdk) target AWS validates the named API against the set of mutating APIs the universal target supports and refuses a read-only one with 400 ValidationException whose message is 'Invalid RequestJson provided. Reason <api> API is not supported.' — the fixed text is 'Invalid RequestJson provided. Reason ' + ' API is not supported.', and the variable part is the API name taken from the request's Target.Arn (here the lowerCamel API name after 'aws-sdk:mq:'). A refused UpdateSchedule is a no-op: GetSchedule still reports the previously stored Target.Arn, Target.Input and ScheduleExpression. The surviving schedule then fires at its at() time: Scheduler assumes Target.RoleArn and performs the named AWS SDK call with Target.Input as the request body, so mq:CreateTags(ResourceArn=<configuration arn>, Tags={...}) is executed once and mq:ListTags on that ARN returns those tags. Reference: EventBridge Scheduler universal-target documentation (managing-targets-universal.html).

Emulator: the check reaches none of its verdicts. It is terminated by the harness at 60.0s. The assertions that precede the firing wait — the ValidationException code/message of the refused UpdateSchedule, and the GetSchedule read-back showing Target.Arn still '…aws-sdk:mq:createTags', the original Target.Input and the unchanged ScheduleExpression — did not raise, so the stall is in the part that follows: the loop that polls mq:ListTags(ResourceArn=<configuration arn>) for the 'scheduled-marker' tag the due occurrence is supposed to write. No tag ever appears while the check is alive.

Hypothesis (stated by neither the Smithy model nor any recorded response): the same non-firing occurrence/dispatch path behind the already-open scheduler non-delivery issues governs universal aws-sdk targets too, so the accepted at() occurrence is never produced and the target SDK call is never made. Related but NOT covering this check (neither carries this check's replay key, and neither exercises an mq universal target or the keep-the-original-target leg of a refused UpdateSchedule): 20261226T092008Z-batch-scheduler-an-accepted-one-time-at-schedule--r2.md (universal aws-sdk:batch:tagResource never fires), 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and 20261227T030048Z-scheduler-sqs-2-causes-an-accepted-one-time.md (SQS-target non-delivery), 20261226T134752Z-kms-scheduler-sqs-a-schedule-admitted-by-an.md (KMS-encrypted schedule non-delivery).

Why: a client that uses the universal target to drive a mutating AWS API on a timer — here tagging an Amazon MQ configuration — gets a schedule that is accepted, reads back correctly, is correctly protected against a bad update, and yet does nothing at its due time. Nothing is written, nothing is retried and no failure is reported, so the client cannot distinguish 'scheduled' from 'done' and its downstream state never changes.

Fix: the scheduler crate's occurrence/dispatch path for a schedule whose Target.Arn is a universal arn:aws:scheduler:::aws-sdk:<service>:<api> target — the at() occurrence must fire, assume Target.RoleArn and perform the named service call with Target.Input as its request, so mq:CreateTags is executed against the configuration ARN; the UpdateSchedule validation and state-retention legs that precede it are not implicated by this check.

Traces: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target

## Evidence
Check iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target (mismatch):
  Error: Check timed out after 60.0s

The check's sequence is: mq:CreateConfiguration(EngineType=ACTIVEMQ) and read its Id/Arn; iam:CreateRole trusted by scheduler.amazonaws.com with an inline policy allowing only mq:CreateTags on that configuration ARN; scheduler:CreateSchedule(Name=<s>, FlexibleTimeWindow={Mode:OFF}, ScheduleExpressionTimezone=UTC, ScheduleExpression=at(<now + lead>), Target={Arn:'arn:aws:scheduler:::aws-sdk:mq:createTags', RoleArn:<role>, Input:'{"ResourceArn":"<cfg arn>","Tags":{"scheduled-marker":"<marker>"}}'}); GetSchedule; scheduler:UpdateSchedule pointing the same schedule at 'arn:aws:scheduler:::aws-sdk:mq:listConfigurations' and assert it is refused; GetSchedule again and assert Target.Arn, Target.Input and ScheduleExpression are unchanged; then poll mq:ListTags(ResourceArn=<cfg arn>) until 'scheduled-marker' == <marker>.

expected: UpdateSchedule refused with 400 ValidationException 'Invalid RequestJson provided. Reason listConfigurations API is not supported.' (fixed text apart from the API name, which comes from the request's Target.Arn), the schedule unchanged, and — after the at() time — mq:ListTags on the configuration returning the scheduled-marker tag written by the schedule's mq:CreateTags occurrence.
actual:  the check never reaches a verdict: it is killed at the 60.0s harness budget while still polling mq:ListTags, i.e. the kept schedule's universal mq:createTags occurrence produced no tag. No assertion before that wait raised, so the refusal and the read-back legs were satisfied; the firing itself is what never happens.

## Steps to Reproduce
1. Boot the emulator.
2. mq:CreateConfiguration(EngineType='ACTIVEMQ', Name=<cfg>) and keep its Arn.
3. iam:CreateRole(RoleName=<role>, AssumeRolePolicyDocument allowing sts:AssumeRole to Service scheduler.amazonaws.com) and iam:PutRolePolicy allowing Action 'mq:CreateTags' on the configuration ARN.
4. scheduler:CreateSchedule(Name=<s>, FlexibleTimeWindow={Mode:'OFF'}, ScheduleExpressionTimezone='UTC', ScheduleExpression='at(<now + short lead>)', Target={Arn:'arn:aws:scheduler:::aws-sdk:mq:createTags', RoleArn:<role arn>, Input:'{"ResourceArn":"<cfg arn>","Tags":{"scheduled-marker":"<marker>"}}'}).
5. scheduler:UpdateSchedule(Name=<s>, same FlexibleTimeWindow/expression, Target={Arn:'arn:aws:scheduler:::aws-sdk:mq:listConfigurations', RoleArn:<role arn>, Input:'{"MaxResults":5}'}). Expect 400 ValidationException 'Invalid RequestJson provided. Reason listConfigurations API is not supported.'
6. scheduler:GetSchedule(Name=<s>) — expect Target.Arn still '…aws-sdk:mq:createTags' with the original Input and expression.
7. After the at() time passes, poll mq:ListTags(ResourceArn=<cfg arn>). Expect Tags to contain 'scheduled-marker': '<marker>'; observe that the tag never appears and the schedule performs no mq:CreateTags at all.
