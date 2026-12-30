Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__mwaa-serverless.classic-bus-rule-target-naming-workflow-rejected
Issue-Key: events__mwaa-serverless.classic-bus-rule-target-naming-workflow-rejected|_refusal#22|AssertionError|raise AssertionError(f"the call was accepted: {result!r}")
Issue-Finder-Service: com.amazonaws.mwaaserverless#AmazonMWAAServerless
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.mwaaserverless#AmazonMWAAServerless
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# events__mwaa-serverless: PutTargets accepts an airflow-serverless workflow ARN as a Classic event-bus rule target instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: PutTargets on a rule of a custom (Classic) event bus accepts a target whose Arn is an MWAA Serverless workflow ARN (arn:aws:airflow-serverless:<region>:<account>:workflow/<name>-<suffix>) with FailedEntryCount 0, instead of refusing the whole call with ValidationException. The refused target must also not be attached to the rule.
Failing check: events__mwaa-serverless.classic-bus-rule-target-naming-workflow-rejected

AWS: Smithy (services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json): PutTargets -> {FailedEntryCount (default 0), FailedEntries}; its modelled errors are ConcurrentModificationException, InternalException, LimitExceededException, ManagedRuleException and ResourceNotFoundException — ValidationException is a service-common refusal not bound to the operation shape, so for the target-service check this is recorded behavior only. The recording shows the call refused as HTTP 400 ValidationException with the message "airflow-serverless is not a supported service for a target." Fixed text of that message: "<service namespace> is not a supported service for a target."; the only variable part is the service namespace taken from the second segment of the rejected target Arn in the request (here "airflow-serverless"). A refusal is a whole-call refusal, not a FailedEntries entry, so after it ListTargetsByRule reports no targets on the rule.

Emulator: PutTargets answers HTTP 200 with {'FailedEntryCount': 0, 'FailedEntries': []} and attaches the workflow ARN as a target of the rule. The target-Arn service namespace is never checked against the set of services a Classic-bus rule target may name.

Why: a client that wires an EventBridge rule straight to an MWAA Serverless workflow is told the wiring succeeded. Against AWS the same template is rejected at deploy time, so the divergence hides a configuration error until the rule fires and silently delivers nothing; an infrastructure-as-code pipeline that treats PutTargets success as proof of a working event path builds on a target that cannot exist.

Fix: PutTargets' input validation in the eventbridge/events service crate — the target-Arn admission check must reject a target whose ARN names a service that is not a supported Classic-bus target with ValidationException 400 and the message above, and must leave the rule's target list unchanged, while continuing to accept supported targets such as an SQS queue ARN on the same rule.

Traces: events__mwaa-serverless.classic-bus-rule-target-naming-workflow-rejected.

## Evidence
Expected (AWS): PutTargets(Rule, EventBusName, Targets=[{Id:'workflow', Arn:<workflow ARN>, RoleArn:<events role>}]) -> HTTP 400, Error.Code 'ValidationException', Error.Message 'airflow-serverless is not a supported service for a target.'; ListTargetsByRule(Rule, EventBusName) then returns [].

Actual (replay):
  File "check_events__mwaa_serverless_classic_bus_rule_target_naming_workflow_rejected.py", line 196, in run
    got = _refusal(lambda: events.put_targets(Rule=rule, EventBusName=bus, Targets=[...]))
  AssertionError: the call was accepted: {'FailedEntryCount': 0, 'FailedEntries': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

The check's assertion is `got == ("ValidationException", "airflow-serverless is not a supported service for a target.")`, followed by `listed == []`. Neither is reached.

Suite context: events__mwaa-serverless 0/1 (0%).

## Steps to Reproduce
1. s3.CreateBucket + PutObject a one-BashOperator YAML definition; iam.CreateRole trusting airflow-serverless.amazonaws.com; mwaa-serverless.CreateWorkflow -> WorkflowArn.
2. events.CreateEventBus(Name=<bus>).
3. events.PutRule(Name=<rule>, EventBusName=<bus>, State='ENABLED', EventPattern='{"source":["..."]}').
4. iam.CreateRole trusting events.amazonaws.com allowing airflow-serverless:StartWorkflowRun on <WorkflowArn>.
5. events.PutTargets(Rule=<rule>, EventBusName=<bus>, Targets=[{'Id':'workflow','Arn':<WorkflowArn>,'RoleArn':<events role>}]) -> observe HTTP 200 FailedEntryCount 0 instead of ValidationException 400.
6. events.ListTargetsByRule(Rule=<rule>, EventBusName=<bus>) -> the workflow target is listed, where AWS lists nothing.
