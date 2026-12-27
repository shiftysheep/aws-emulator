Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target
Issue-Key: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target|run#21|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.mq#mq com.amazonaws.scheduler#AWSChronosService
Issue-Commit: dbbd9a74089559b0fc40517760a3eb2deef87880

# iam__mq__scheduler: the universal aws-sdk:mq:createTags target of a schedule kept after a refused UpdateSchedule never fires — the MQ configuration is never tagged, so the check reaches no verdict

> _Note: this issue was identified against the code base at commit `dbbd9a74089559b0fc40517760a3eb2deef87880`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSchedule

## Description
ONE net-new root cause, grounded in the single failing behavioral check under the service heading `### iam__mq__scheduler`, which is neither stub-blocked nor marked OWNED in this replay.

=== Cause 1 of 1: an accepted one-time at() schedule whose Target is the universal target arn:aws:scheduler:::aws-sdk:mq:createTags never performs the CreateTags call when it comes due, so the MQ configuration never receives the scheduled tag and the check is cut off with no verdict. Failing check id: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target ===

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json) models UpdateSchedule as PUT /schedules/{Name} -> 200 with a required ScheduleArn and required input Name, ScheduleExpression, Target, FlexibleTimeWindow; its client-side refusal is ValidationException (httpError 400), and GetSchedule (GET /schedules/{Name} -> 200) echoes the stored Target. Target.Arn is required and may name a universal target (Target's own documentation: "EventBridge Scheduler supports templated target that invoke common API operations, as well as universal targets that you can customize to invoke over 6,000 API operations across more than 270 services"), with the invoked request supplied as Target.Input. The model says nothing about which universal API operations are eligible or about dispatch, so the rest is recorded behavior only: UpdateSchedule that repoints a working aws-sdk:mq:createTags schedule at the read-only aws-sdk:mq:listConfigurations is refused ValidationException with the message "Invalid RequestJson provided. Reason listConfigurations API is not supported." — fixed text 'Invalid RequestJson provided. Reason ' + the universal target's API name taken from Target.Arn + ' API is not supported.'; the refused update leaves Target.Arn, Target.Input and ScheduleExpression exactly as they were; and when the untouched schedule comes due it assumes Target.RoleArn and performs mq CreateTags with Target.Input, so mq ListTags(ResourceArn=<configuration arn>) then reports the scheduled tag key/value from that Input.

Emulator: the check never completes. It is cut off while polling mq ListTags for the tag the kept schedule should have written — "Check timed out after 60.0s" — so the configuration never carries the scheduled tag within the run. Nothing before that point raised: this check asserts the UpdateSchedule refusal code and message and the unchanged Target.Arn/Target.Input/ScheduleExpression BEFORE it waits for the occurrence, and none of those assertions fired, so the refusal and the preserved target are not reported as diverging. The unreached leg is the universal-target invocation. This matches the emulator's other universal-target failures in the same replay (batch__scheduler's aws-sdk:batch:tagResource target, owned by 20261226T092008Z-batch-scheduler-an-accepted-one-time-at-schedule--r2.md, and iam__sagemaker__scheduler__sts's SageMaker target, owned by 20261209T223752Z-iam-sagemaker-scheduler-sts-a-minimum-privilege-one.md — neither of which carries this check's replay key, so it is unowned and filed here). Hypothesis (not stated by the model or the recording): no aws-sdk:<service>:<api> universal target is dispatched at all, so the wait can never be satisfied and consumes the harness budget.

Why: a client schedules a one-shot mutation against any of Scheduler's universal targets, gets HTTP 200 from CreateSchedule/UpdateSchedule and reads the stored target back intact, and the mutation simply never happens — with no error, no State change and no dead-letter record to observe. Automation built on universal targets (tagging, cleanup, scale-down jobs) silently does nothing, and a test or operator waiting for the effect blocks until its own timeout.

Fix: the Scheduler occurrence/invocation path for universal (aws-sdk:<service>:<api>) targets — a due occurrence must assume Target.RoleArn and issue the named service API call with Target.Input as the request body. It is not UpdateSchedule's validation of unsupported universal APIs, nor the state that preserves the original target across a refused update: both already behave as recorded in this run.

Traces: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target.

All run-literal values (the configuration and role names sim2real-xsvc-*, the tag value m-<hex>, the account, the region and the at() instant) are per-run state filling the template; the requirement is that the stored universal target's API call is performed with Target.Input when the occurrence is due.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 350/365 passed (95.9%), 15 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service heading `### iam__mq__scheduler`: 1/2 passed, 1 failed — the failure below is neither stub-blocked nor OWNED.

[mismatch] iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target
  Error: Check timed out after 60.0s

The check's order of assertions pins where it stopped. It (1) creates an MQ configuration and an execution role allowed only mq:CreateTags on that configuration, (2) CreateSchedule with ScheduleExpression at(<now+75s>), ScheduleExpressionTimezone 'UTC', FlexibleTimeWindow {'Mode':'OFF'} and Target {'Arn': 'arn:aws:scheduler:::aws-sdk:mq:createTags', 'RoleArn': <role>, 'Input': '{"ResourceArn": <cfg arn>, "Tags": {"scheduled-marker": <marker>}}'}, (3) asserts UpdateSchedule to 'arn:aws:scheduler:::aws-sdk:mq:listConfigurations' is refused with exactly ('ValidationException', 'Invalid RequestJson provided. Reason listConfigurations API is not supported.'), (4) asserts GetSchedule still reads Target.Arn == '...aws-sdk:mq:createTags', Target.Input == the original request and the unchanged ScheduleExpression, and only then (5) polls mq ListTags(ResourceArn=<cfg arn>) for up to 200 s for Tags['scheduled-marker'] == <marker>. None of the assertions in (3) or (4) raised; the run ends inside (5).

EXPECTED (recorded behavior only; the model describes universal targets but no dispatch): mq ListTags on the configuration reports the scheduled tag written by the kept aws-sdk:mq:createTags target after the at() instant.
ACTUAL (emulator): the tag never appears; the check is cut off at the 60 s harness cap with the invocation leg unsatisfied.

Model grounding — smithy_query query="operation" operation="UpdateSchedule,GetSchedule" and query="shape" shape="Target" on services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json: UpdateSchedule PUT /schedules/{Name} -> 200 with required ScheduleArn; required input Name, ScheduleExpression, Target, FlexibleTimeWindow; errors ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500). Target.Arn required (@length 1-1600) and documented to accept universal targets; Target.RoleArn required; Target.Input is the request passed to the target.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or just the check id in trace_ids).
2. mq CreateConfiguration(EngineType='ACTIVEMQ', Name=<name>, Tags={'sim2real':'true'}) and keep its Id and Arn.
3. iam CreateRole with a trust policy allowing sts:AssumeRole to Principal {'Service':'scheduler.amazonaws.com'}, then PutRolePolicy granting ONLY mq:CreateTags on that configuration ARN.
4. scheduler CreateSchedule(Name=<sched>, ScheduleExpression='at(<now+75s as %Y-%m-%dT%H:%M:%S>)', ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, Target={'Arn':'arn:aws:scheduler:::aws-sdk:mq:createTags','RoleArn':<role arn>,'Input':'{"ResourceArn": "<cfg arn>", "Tags": {"scheduled-marker": "<marker>"}}'}) — retry only while the fresh role is not yet assumable.
5. Negative control (already passing — keep it passing): scheduler UpdateSchedule(Name=<sched>, same expression/timezone/FlexibleTimeWindow, Target={'Arn':'arn:aws:scheduler:::aws-sdk:mq:listConfigurations','RoleArn':<role arn>,'Input':'{"MaxResults": 5}'}) must be refused ('ValidationException', 'Invalid RequestJson provided. Reason listConfigurations API is not supported.'), and GetSchedule must still read Target.Arn 'arn:aws:scheduler:::aws-sdk:mq:createTags', the original Target.Input and the unchanged ScheduleExpression.
6. Poll mq ListTags(ResourceArn=<cfg arn>) across and past the at() instant. EXPECTED: Tags['scheduled-marker'] == <marker>, written by the kept universal target. OBSERVED: the tag never appears and the check is killed at the harness cap.
7. Re-replay iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target end to end; a fix should let it pass within its budget rather than merely get further.
