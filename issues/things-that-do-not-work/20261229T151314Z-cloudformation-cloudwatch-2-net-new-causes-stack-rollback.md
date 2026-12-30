Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudwatch.deploy-composite-alarm-rollback-trigger-rolls-back-the-create-when-its-child-fires cloudformation__cloudwatch.deploy-trigger-alarm-entering-alarm-during-create-monitoring-rolls-back-the-new-stack cloudformation__cloudwatch.deploy-create-stack-with-six-rollback-triggers-rejected
Issue-Key: cloudformation__cloudwatch.deploy-composite-alarm-rollback-trigger-rolls-back-the-create-when-its-child-fires|run#14|AssertionError|assert ends["fires"]["StackStatus"] == "ROLLBACK_COMPLETE", (
Issue-Key: cloudformation__cloudwatch.deploy-trigger-alarm-entering-alarm-during-create-monitoring-rolls-back-the-new-stack|run#16|AssertionError|assert ends["breach"]["StackStatus"] == "ROLLBACK_COMPLETE", (
Issue-Key: cloudformation__cloudwatch.deploy-create-stack-with-six-rollback-triggers-rejected|run#11|AssertionError|assert code == "ValidationError" and message.startswith(_HEAD) and message.endswith(_TAIL), (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation__cloudwatch: 2 net-new causes — stack rollback triggers are never monitored, and the >5-trigger refusal is worded wrongly

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two distinct net-new root causes, grounded in 3 failing behavioral checks under the `cloudformation__cloudwatch` heading. A fixer must close both before submitting.

Cause 1 of 2: RollbackConfiguration triggers are accepted but never monitored, so an alarm that fires during the monitoring period does not roll the stack back.
AWS: CreateStack/UpdateStack RollbackConfiguration.RollbackTriggers names CloudWatch alarms (AWS::CloudWatch::Alarm and AWS::CloudWatch::CompositeAlarm) that CloudFormation watches for MonitoringTimeInMinutes after the resources settle; if any named alarm enters ALARM during that window the operation is rolled back and the stack ends ROLLBACK_COMPLETE with the stack-level reason naming the trigger.
Emulator: both the composite-alarm leg and the metric-alarm breach leg reach CREATE_COMPLETE — the firing alarm has no effect on the stack at all.
Why: a client that guards a deployment with rollback triggers gets a stack reported as healthy while its own alarm is in ALARM; the safety mechanism is inert and a bad deploy is never reverted.
Fix: the stack-operation monitoring stage that evaluates RollbackConfiguration.RollbackTriggers against CloudWatch alarm state and initiates rollback.
Traces: cloudformation__cloudwatch.deploy-composite-alarm-rollback-trigger-rolls-back-the-create-when-its-child-fires; cloudformation__cloudwatch.deploy-trigger-alarm-entering-alarm-during-create-monitoring-rolls-back-the-new-stack

Cause 2 of 2: the refusal for more than five rollback triggers is not AWS's.
AWS: RollbackConfiguration.RollbackTriggers is capped at 5 members; a sixth is refused 400 ValidationError before any resource is created, with AWS's wording for that cap. The check holds AWS's exact (code, message) pair; AWS's exact string is recorded behavior only here, but its shape is the standard constraint sentence with the offending count from the request and the limit 5.
Emulator: ValidationError "1 validation error detected: Value '6 items' at 'rollbackConfiguration.rollbackTriggers' failed to satisfy constraint: Member must have length less than or equal to 5", which does not match.
Why: a client surfacing or matching the refusal sees a different message than AWS's for the same rejected input.
Fix: the CreateStack input validation for RollbackConfiguration and its constraint-message rendering.
Traces: cloudformation__cloudwatch.deploy-create-stack-with-six-rollback-triggers-rejected

## Evidence
Cause 1 — AssertionError: firing composite leg ended 'CREATE_COMPLETE', expected ROLLBACK_COMPLETE; AssertionError: breach leg ended 'CREATE_COMPLETE', expected ROLLBACK_COMPLETE.
Cause 2 — AssertionError: six triggers were refused with ('ValidationError', "1 validation error detected: Value '6 items' at 'rollbackConfiguration.rollbackTriggers' failed to satisfy constraint: Member must have length less than or equal to 5").

## Steps to Reproduce
Replay the behavioral suite and re-run the three check ids in trace_ids. Individually: CreateStack with RollbackConfiguration naming a CloudWatch alarm (and a composite alarm whose child fires) and MonitoringTimeInMinutes set, drive the alarm into ALARM during the monitoring window and poll DescribeStacks for ROLLBACK_COMPLETE; and CreateStack with six RollbackTriggers and compare the (code, message) of the refusal.
