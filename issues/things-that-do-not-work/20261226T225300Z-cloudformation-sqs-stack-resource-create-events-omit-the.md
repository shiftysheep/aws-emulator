Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sqs.stack-event-detailed-status-configuration-complete-precedes-create-complete
Issue-Key: cloudformation__sqs.stack-event-detailed-status-configuration-complete-precedes-create-complete|run#6|AssertionError|assert rows == [
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sqs#AmazonSQS
Issue-Commit: e5b75d94b84fe70f5930d0a4a5fa65f80f473f5d

# cloudformation__sqs: stack-resource create events omit the CONFIGURATION_COMPLETE DetailedStatus row, so DescribeStackEvents reports three rows instead of four

> _Note: this issue was identified against the code base at commit `e5b75d94b84fe70f5930d0a4a5fa65f80f473f5d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackEvents

## Description
One net-new root cause in the CloudFormation stack-event surface, grounded in a failing behavioral check of cloudformation__sqs. No open issue carries this replay key; the closest filed work (20261216T215252Z-cloudformation-sqs-ssm-describestackevents-rows-omit-the-physicalresourceid.md) is about the PhysicalResourceId member of event rows, not about DetailedStatus.

Cause 1 of 1: the per-resource create-event sequence of a stack resource never carries DetailedStatus, and the 'Eventual consistency check initiated' row it belongs to is never emitted.
AWS: Smithy com.amazonaws.cloudformation#CloudFormation models StackEvent.DetailedStatus as the enum DetailedStatus with values CONFIGURATION_COMPLETE and VALIDATION_FAILED; its documentation states CONFIGURATION_COMPLETE means 'all of the resources in the stack have reached that event' (see 'Understand CloudFormation stack creation events' in the CloudFormation User Guide). For a resource whose create succeeds, DescribeStackEvents reports, oldest first, four rows for that logical id, as (ResourceStatus, ResourceStatusReason, DetailedStatus): (CREATE_IN_PROGRESS, absent, absent), (CREATE_IN_PROGRESS, 'Resource creation Initiated', absent), (CREATE_IN_PROGRESS, 'Eventual consistency check initiated', CONFIGURATION_COMPLETE), (CREATE_COMPLETE, absent, absent). The fixed texts here are the reason strings 'Resource creation Initiated' and 'Eventual consistency check initiated' and the enum value CONFIGURATION_COMPLETE; the logical id, stack name and timestamps are per-run values.
Emulator: only three rows are emitted for the resource — (CREATE_IN_PROGRESS, None, None), (CREATE_IN_PROGRESS, 'Resource creation Initiated', None), (CREATE_COMPLETE, None, None). The CONFIGURATION_COMPLETE row is missing entirely, so no event the emulator serves ever populates the modelled DetailedStatus member for a successful create.
Why: CONFIGURATION_COMPLETE is the documented signal that a resource has finished configuring and that dependents may be observed; a client (or the console view, or a deploy script that waits on the configuration-complete event rather than on the terminal stack status) sees the member always absent and either waits forever or concludes the resource type does not report it. It also makes the event stream an unreliable audit of what the stack did.
Fix: the CloudFormation stack-event recorder for resource provisioning (the event rows it appends around a resource's create) and the DescribeStackEvents serializer that must carry the DetailedStatus member when a row has one.
Traces: cloudformation__sqs.stack-event-detailed-status-configuration-complete-precedes-create-complete.

## Evidence
Check cloudformation__sqs.stack-event-detailed-status-configuration-complete-precedes-create-complete, verdict [mismatch]:
  AssertionError: queue events (status, reason, DetailedStatus): [('CREATE_IN_PROGRESS', None, None), ('CREATE_IN_PROGRESS', 'Resource creation Initiated', None), ('CREATE_COMPLETE', None, None)]
Expected (the four rows AWS reports for the AWS::SQS::Queue logical id, oldest first):
  ('CREATE_IN_PROGRESS', None, None)
  ('CREATE_IN_PROGRESS', 'Resource creation Initiated', None)
  ('CREATE_IN_PROGRESS', 'Eventual consistency check initiated', 'CONFIGURATION_COMPLETE')
  ('CREATE_COMPLETE', None, None)
Actual: the third row is absent, so DetailedStatus is never set on any row.
The stack reached CREATE_COMPLETE and the queue itself was created correctly, so this is purely the event stream's shape.

## Steps to Reproduce
1. CreateStack with a one-resource template: Resources.Queue = {"Type": "AWS::SQS::Queue", "Properties": {"QueueName": "<name>", "VisibilityTimeout": 45}}.
2. Poll DescribeStacks until the stack reaches CREATE_COMPLETE.
3. Page DescribeStackEvents for the stack id and keep the rows whose LogicalResourceId is 'Queue', oldest first, reading (ResourceStatus, ResourceStatusReason, DetailedStatus).
4. Only three rows come back and none carries DetailedStatus; AWS returns four, the third being ('CREATE_IN_PROGRESS', 'Eventual consistency check initiated', 'CONFIGURATION_COMPLETE').
5. Or replay check cloudformation__sqs.stack-event-detailed-status-configuration-complete-precedes-create-complete.
