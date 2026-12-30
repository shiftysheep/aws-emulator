Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__memorydb.create-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__memorydb.create-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.memorydb#AmazonMemoryDB
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudtrail__events__memorydb: a MemoryDB CreateParameterGroup call never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateParameterGroup

## Description
Cause 1 of 1: the CloudTrail-to-EventBridge management-event path produces nothing for MemoryDB.

AWS: with a trail logging management events for the account, a memorydb:CreateParameterGroup call is recorded by CloudTrail (eventSource `memorydb.amazonaws.com`) and republished on the account's default event bus as an event with `detail-type: "AWS API Call via CloudTrail"` and `source: "aws.memorydb"`, carrying the trail record under `detail` (eventSource, eventName `CreateParameterGroup`, eventID, eventTime, userIdentity, `requestParameters.parameterGroupName` as submitted). A default-bus rule matching that source, detail-type and detail.eventName delivers it to its SQS target within the propagation window (recorded behavior only; the check cites the EventBridge service-event-via-CloudTrail guide and CloudTrail record contents).

Emulator: nothing arrives. The check creates the trail, the rule and the queue, fires CreateParameterGroup, then polls the rule's SQS target until it is cut at its 60 s budget with no message, so neither the event envelope nor its detail can be graded.

Why: every CloudTrail-driven automation (compliance rules, security detections, audit fan-out) depends on API calls reappearing on the default bus; against the emulator such a rule never fires and the account's trail has no observable effect on EventBridge.

Fix: the CloudTrail management-event recording path for the MemoryDB crate plus the default-bus ingestion that turns a trail record into an 'AWS API Call via CloudTrail' event and matches it against default-bus rules.

Traces: cloudtrail__events__memorydb.create-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event (check timed out after 60.0 s with nothing delivered).

## Evidence
Verdict mismatch, detail: `Check timed out after 60.0s`. The check's only unbounded wait is its trigger phase, which calls memorydb.create_parameter_group and then polls the rule's SQS target for a matching event; no message was ever received, so the far_end envelope/detail assertions (source `aws.memorydb`, detail-type `AWS API Call via CloudTrail`, detail.requestParameters.parameterGroupName = the created group) were never reached.

Expected: one SQS message carrying the republished CloudTrail event for the CreateParameterGroup call.
Actual: no message within the whole budget.

## Steps to Reproduce
1. Create a trail logging management events for the account and StartLogging.
2. Create a default-bus rule matching {"source": ["aws.memorydb"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventName": ["CreateParameterGroup"]}} with an SQS queue target (queue policy admitting events.amazonaws.com).
3. Call memorydb.create_parameter_group(ParameterGroupName=<run-unique name>, Family=<a valid family>).
4. Poll the queue: AWS delivers one event whose detail.requestParameters.parameterGroupName is that name; the emulator delivers nothing.
