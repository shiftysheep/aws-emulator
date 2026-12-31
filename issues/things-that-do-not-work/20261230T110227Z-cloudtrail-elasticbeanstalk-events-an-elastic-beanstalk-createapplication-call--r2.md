Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__elasticbeanstalk__events.create-application-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__elasticbeanstalk__events.create-application-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 17e52263d2cd977a1ef396718a8ec776320a3040

# cloudtrail__elasticbeanstalk__events: an Elastic Beanstalk CreateApplication call still never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event — the fix filed under 20261229T164716Z did not restore delivery

> _Note: this issue was identified against the code base at commit `17e52263d2cd977a1ef396718a8ec776320a3040`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
ONE net-new root cause in the cloudtrail__elasticbeanstalk__events pairing, grounded in a failing behavioral check the suite report marked neither ALREADY FILED nor OWNED. The issue 20261229T164716Z-cloudtrail-elasticbeanstalk-events-an-elastic-beanstalk-createapplication-call.md is marked FIXED for exactly this check id, but the check still fails the same way (killed at its 60 s budget with nothing delivered); this is not a refusal — nothing is refused at all — so it is reported as the same unresolved delivery gap rather than as a new defect. Sibling OPEN issues describe the identical gap for other services and share the ingestion path: 20261230T051947Z-cloudtrail-elasticache-events-an-elasticache-createcacheparametergroup-recorded-by.md and 20261230T075009Z-cloudtrail-events-keyspaces-a-createkeyspace-recorded-by-the-1378ac.md. A check killed on the harness budget emits no replay key, so it can never be marked OWNED and resurfaces on every sweep.

Cause 1 of 1: the CloudTrail-to-EventBridge management-event path produces nothing for Elastic Beanstalk. Failing check id: cloudtrail__elasticbeanstalk__events.create-application-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) — CreateApplication takes ApplicationName (@length 1..100), Description (@length 0..200) and Tags, and answers 200 with an ApplicationDescription; its cloudTrailEventSource is 'elasticbeanstalk.amazonaws.com'. Recorded behavior only (the check cites the Elastic Beanstalk CloudTrail guide and the EventBridge service-event-via-CloudTrail guide): with a trail logging management events for the account, that call is recorded by CloudTrail and republished on the account's DEFAULT event bus as an event with source 'aws.elasticbeanstalk', detail-type 'AWS API Call via CloudTrail', version '0', the caller's account and region, a non-empty id, a Z-suffixed time and resources []; under `detail` it carries the trail record — eventSource 'elasticbeanstalk.amazonaws.com', eventName 'CreateApplication', awsRegion, recipientAccountId, eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, a <digits>.<digits> eventVersion, a non-empty eventID and Z-suffixed eventTime, userIdentity of the caller's kind, a non-empty sourceIPAddress, requestParameters naming applicationName and description, and NO responseElements and no errorCode/errorMessage for a served write. A default-bus rule matching that source, detail-type and detail.eventName/requestParameters prefix delivers it to its SQS target within the propagation window. The generated application name, the ids, timestamps and the source address are per-run values; that the event is delivered and matched is the requirement.

Emulator: nothing arrives. The check wires the queue (with a policy admitting events.amazonaws.com for the rule ARN), puts the rule and target (both accepted — PutRule returned the expected ARN and FailedEntryCount was 0), fires CreateApplication and then drains the target queue on a 1 s loop; it is killed at its 60 s budget with no message, so neither the envelope assertions (source/detail-type/version/account/region/id/time/resources) nor the detail assertions were ever reached. Nothing is refused: no HTTP status, no error code and no error message is produced, so there is no diverging status/code/message to quote — delivery itself is the requirement and its absence is the divergence.

Why: every CloudTrail-driven automation (compliance rules, security detections, audit fan-out, change notification) depends on API calls reappearing on the default bus. Against the emulator such a rule never fires, so the account's trail has no observable effect on EventBridge and a client cannot distinguish 'event still propagating' from 'never published'.

Fix: the CloudTrail management-event recording path for the Elastic Beanstalk crate plus the default-bus ingestion that turns a trail record into an 'AWS API Call via CloudTrail' event (source 'aws.<service>', detail = the trail record) and matches it against default-bus rules and their targets. The EventBridge rule/target handlers themselves accepted the wiring and are not implicated.

Traces: cloudtrail__elasticbeanstalk__events.create-application-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event (killed at its 60 s budget with nothing delivered).

## Evidence
Suite report (Total: 220/251 passed, 87.6%), per-service line '  cloudtrail__elasticbeanstalk__events 0/1 (0%) 1 failed':

#### [mismatch] cloudtrail__elasticbeanstalk__events.create-application-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
  Error: Check timed out after 60.0s

The check's phases are ('wire', 'trigger', 'far_end'); the only unbounded wait is 'trigger', which calls elasticbeanstalk.create_application and then polls the rule's SQS target via receive_message (WaitTimeSeconds=1) for a matching event, retrying the create up to 5 times. No message was ever received, so the far_end assertions (source 'aws.elasticbeanstalk', detail-type 'AWS API Call via CloudTrail', detail.eventName 'CreateApplication', detail.requestParameters.applicationName = the created application, detail.responseElements None) were never reached.

Expected: one SQS message carrying the republished CloudTrail event for the CreateApplication call.
Actual: no message within the whole budget; nothing refused.

This is the same check and the same symptom that 20261229T164716Z-cloudtrail-elasticbeanstalk-events-an-elastic-beanstalk-createapplication-call.md was closed as FIXED for.

## Steps to Reproduce
Boot the emulator and point botocore clients (cloudtrail, elasticbeanstalk, events, sqs) at it.

1. Ensure a trail logging management events for the account is created and logging.
2. sqs.create_queue(QueueName=<run-unique>); read its QueueArn; set its Policy to one statement allowing Principal {"Service": "events.amazonaws.com"} to sqs:SendMessage on that queue ARN with Condition ArnEquals aws:SourceArn = the rule ARN.
3. events.put_rule(Name=<queue name>-rule, EventPattern={"source": ["aws.elasticbeanstalk"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventSource": ["elasticbeanstalk.amazonaws.com"], "eventName": ["CreateApplication"], "requestParameters": {"applicationName": [{"prefix": <run prefix>}]}}}) and events.put_targets(Rule=<rule>, Targets=[{"Id": "queue", "Arn": <queue arn>}]) — both are accepted today.
4. eb.create_application(ApplicationName=<run prefix>-0, Description=<text>).
5. Poll sqs.receive_message on the target queue: AWS delivers one message whose body is the republished event (source 'aws.elasticbeanstalk', detail-type 'AWS API Call via CloudTrail', detail.requestParameters.applicationName = that name); the emulator delivers nothing until the caller gives up.

Then re-replay the check id in trace_ids.
