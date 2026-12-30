Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__sns.create-topic-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__sns.create-topic-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# cloudtrail__events__sns: a CreateTopic API call recorded by the account's trail never reaches a default-bus rule, so no AWS API Call via CloudTrail event is ever delivered

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTopic

## Description
Cause 1 of 1: the CloudTrail-to-EventBridge management-event path produces nothing.

AWS: with a multi-Region trail logging management events, an sns:CreateTopic call is recorded by CloudTrail and republished on the account's default event bus as a detail-type 'AWS API Call via CloudTrail' event whose source is 'aws.sns'; a default-bus rule matching that source and eventName delivers it to its target (an SQS queue here) within the propagation window, with the trail record under `detail` (eventSource, eventName, eventVersion, eventID, eventTime, userIdentity, sourceIPAddress, requestParameters.name) (recorded behavior only; references cited in the check: SNS CloudTrail logging guide, EventBridge service-event-via-CloudTrail guide, CloudTrail record contents).
Emulator: nothing arrives. The check consumes its whole 60 s budget polling the rule's target and is cut with no event, so neither the envelope nor the record can be graded.
Why: every CloudTrail-driven automation (compliance rules, security detections, audit fan-out) depends on API calls reappearing as events; against the emulator such a rule never fires and the account's trail has no observable effect.
Fix: the CloudTrail trail's management-event recording path and its republication onto the default EventBridge bus (the trail delivery component plus the default-bus ingestion that turns a trail record into an 'AWS API Call via CloudTrail' event).
Traces: cloudtrail__events__sns.create-topic-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event (check timed out after 60.0s with nothing delivered).

## Evidence
Verdict mismatch, detail: "Check timed out after 60.0s". The check's only unbounded wait is the trigger phase, which fires CreateTopic and then polls the rule's SQS target for a matching event; no event was ever received, so the far_end envelope/detail assertions were never reached.

## Steps to Reproduce
1. Create a trail logging management events for the account and start logging.
2. Create a default-bus rule matching {"source": ["aws.sns"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventName": ["CreateTopic"]}} with an SQS queue target (queue policy admitting events.amazonaws.com).
3. Call sns.create_topic(Name=<run-unique name>).
4. Poll the queue: AWS delivers one event whose detail.requestParameters.name is the topic name; the emulator delivers nothing.
