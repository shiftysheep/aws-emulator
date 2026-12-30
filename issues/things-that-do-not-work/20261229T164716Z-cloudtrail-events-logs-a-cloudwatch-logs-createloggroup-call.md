Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__logs.create-log-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__logs.create-log-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudtrail__events__logs: a CloudWatch Logs CreateLogGroup call never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLogGroup

## Description
Cause 1 of 1: the CloudTrail-to-EventBridge management-event path produces nothing for CloudWatch Logs.

AWS: with a trail logging management events for the account, a logs:CreateLogGroup call is recorded by CloudTrail (eventSource `logs.amazonaws.com`) and republished on the account's default event bus as an event with `detail-type: "AWS API Call via CloudTrail"` and `source: "aws.logs"`, carrying the trail record under `detail` — eventSource, eventName `CreateLogGroup`, eventID, eventTime, userIdentity, `requestParameters.logGroupName` and `requestParameters.tags` as submitted, with `responseElements` null because CreateLogGroup has no output. A default-bus rule matching that source, detail-type and detail.eventName delivers it to its SQS target within the propagation window (recorded behavior only; the check cites the EventBridge service-event-via-CloudTrail guide and CloudTrail record contents).

Emulator: nothing arrives. The check creates the trail, the rule and the queue, fires CreateLogGroup, then polls the rule's SQS target until it is cut at its 60 s budget with no message, so neither the event envelope nor its detail can be graded.

Why: every CloudTrail-driven automation (compliance rules, security detections, audit fan-out) depends on API calls reappearing on the default bus; against the emulator such a rule never fires and the account's trail has no observable effect on EventBridge.

Fix: the CloudTrail management-event recording path for the CloudWatch Logs crate plus the default-bus ingestion that turns a trail record into an 'AWS API Call via CloudTrail' event and matches it against default-bus rules.

Traces: cloudtrail__events__logs.create-log-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event (check timed out after 60.0 s with nothing delivered).

## Evidence
Verdict mismatch, detail: `Check timed out after 60.0s`. The check's only unbounded wait is its trigger phase, which calls logs.create_log_group(logGroupName=<name>, tags={...}) and then polls the rule's SQS target for a matching event; no message was ever received, so the far_end assertions (source `aws.logs`, detail-type `AWS API Call via CloudTrail`, detail.requestParameters.tags equal to the submitted tag map, detail.responseElements null) were never reached.

Expected: one SQS message carrying the republished CloudTrail event for the CreateLogGroup call.
Actual: no message within the whole budget.

## Steps to Reproduce
1. Create a trail logging management events for the account and StartLogging.
2. Create a default-bus rule matching {"source": ["aws.logs"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventName": ["CreateLogGroup"]}} with an SQS queue target (queue policy admitting events.amazonaws.com).
3. Call logs.create_log_group(logGroupName=<run-unique name>, tags={"sim2real": <check>}).
4. Poll the queue: AWS delivers one event whose detail.requestParameters.logGroupName is that name; the emulator delivers nothing.
