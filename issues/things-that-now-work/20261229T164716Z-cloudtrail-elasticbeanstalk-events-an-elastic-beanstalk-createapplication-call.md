Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__elasticbeanstalk__events.create-application-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__elasticbeanstalk__events.create-application-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudtrail__elasticbeanstalk__events: an Elastic Beanstalk CreateApplication call never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Cause 1 of 1: the CloudTrail-to-EventBridge management-event path produces nothing for Elastic Beanstalk.

AWS: with a trail logging management events for the account, an elasticbeanstalk:CreateApplication call is recorded by CloudTrail (eventSource `elasticbeanstalk.amazonaws.com`) and republished on the account's default event bus as an event with `detail-type: "AWS API Call via CloudTrail"` and `source: "aws.elasticbeanstalk"`, carrying the trail record under `detail` (eventSource, eventName `CreateApplication`, eventID, eventTime, userIdentity, requestParameters including `applicationName`, and no responseElements beyond what the service records). A default-bus rule matching that source, detail-type and detail.eventName delivers it to its target — an SQS queue here — within the propagation window (recorded behavior only; the check cites the Elastic Beanstalk CloudTrail logging guide and the EventBridge service-event-via-CloudTrail guide).

Emulator: nothing arrives. The check creates the trail, the rule and the queue, fires CreateApplication, then polls the rule's SQS target until it is cut at its 60 s budget with no message, so neither the event envelope nor its detail can be graded.

Why: every CloudTrail-driven automation (compliance rules, security detections, audit fan-out, change notification) depends on API calls reappearing on the default bus; against the emulator such a rule never fires and the account's trail has no observable effect on EventBridge.

Fix: the CloudTrail management-event recording path for the Elastic Beanstalk crate plus the default-bus ingestion that turns a trail record into an 'AWS API Call via CloudTrail' event and matches it against default-bus rules.

Traces: cloudtrail__elasticbeanstalk__events.create-application-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event (check timed out after 60.0 s with nothing delivered).

## Evidence
Verdict mismatch, detail: `Check timed out after 60.0s`. The check's only unbounded wait is its trigger phase, which calls elasticbeanstalk.create_application and then polls the rule's SQS target for a matching event; no message was ever received, so the far_end envelope/detail assertions (source `aws.elasticbeanstalk`, detail-type `AWS API Call via CloudTrail`, detail.requestParameters.applicationName = the created application) were never reached.

Expected: one SQS message carrying the republished CloudTrail event for the CreateApplication call.
Actual: no message within the whole budget.

## Steps to Reproduce
1. Create a trail logging management events for the account and StartLogging.
2. Create a default-bus rule matching {"source": ["aws.elasticbeanstalk"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventName": ["CreateApplication"]}} with an SQS queue target (queue policy admitting events.amazonaws.com).
3. Call elasticbeanstalk.create_application(ApplicationName=<run-unique name>).
4. Poll the queue: AWS delivers one event whose detail.requestParameters.applicationName is that name; the emulator delivers nothing.
