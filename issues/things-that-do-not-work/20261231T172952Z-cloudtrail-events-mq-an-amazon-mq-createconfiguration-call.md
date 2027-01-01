Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__mq.create-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__mq.create-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.mq#mq
Issue-Commit: 7265f4fcdff0f8a7a41c2c2fd3f5249b1eb8a956

# cloudtrail__events__mq: an Amazon MQ CreateConfiguration call recorded by the account's trail never reaches a default-bus rule, so no 'AWS API Call via CloudTrail' event is ever delivered

> _Note: this issue was identified against the code base at commit `7265f4fcdff0f8a7a41c2c2fd3f5249b1eb8a956`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfiguration

## Description
Cause 1 of 1: the CloudTrail-to-EventBridge management-event republication path produces nothing for Amazon MQ, so a default-bus rule matching `aws.amazonmq` / `AWS API Call via CloudTrail` never fires.

AWS: with a trail logging management events for the account, an `mq:CreateConfiguration` call (Smithy: CreateConfiguration, POST /v1/configurations, success 200; output members Arn/arn, Id/id, Name/name, AuthenticationStrategy/authenticationStrategy, Created/created, LatestRevision/latestRevision — ConfigurationRevision with `revision`) is recorded by CloudTrail and republished on the account's default event bus as an event whose `source` is `aws.amazonmq` and whose `detail-type` is `AWS API Call via CloudTrail`. A default-bus rule whose pattern matches that source and detail-type plus `detail.eventSource` = `amazonmq.amazonaws.com`, `detail.eventName` = `CreateConfiguration` and a `detail.requestParameters.name` prefix delivers one such event to its target (an SQS queue here) inside the propagation window. The event carries the standard envelope (`version` "0", the caller's `account`, the request's `region`, a non-empty `id`, an RFC3339 `time` ending in `Z`, `resources` []) and, under `detail`, the trail record: `eventSource` `amazonmq.amazonaws.com`, `eventName` `CreateConfiguration`, `awsRegion`, `recipientAccountId`, `eventType` `AwsApiCall`, `eventCategory` `Management`, `managementEvent` true, `readOnly` false, a `<major>.<minor>` `eventVersion`, non-empty `eventID` and `Z`-suffixed `eventTime`, a `userIdentity` whose `type` matches the caller's principal kind and whose `accountId` is the caller's, a non-empty `sourceIPAddress`, `requestParameters.engineType` echoing the request, and `responseElements` repeating the configuration the API returned (`id`, `arn`, `name`, lowercased `authenticationStrategy`, and `latestRevision.revision` = 1 for a freshly created configuration), with no `errorCode`/`errorMessage` for a successful write. The member and wire names above are from the model; the record layout is recorded behavior only (references cited by the check: the Amazon MQ CloudTrail logging guide, the EventBridge service-event-via-CloudTrail guide, and the CloudTrail record-contents reference).

Emulator: nothing is ever delivered. `CreateConfiguration` itself is served — the handler in services/service-com-amazonaws-mq-mq/src/ops/create_configuration.rs is implemented and mints the configuration, so the check gets past its wiring and trigger calls — but the rule's SQS target stays empty. The check spends its entire 60 s budget re-firing the trigger (up to 5 attempts) and polling the queue and is cut with `Check timed out after 60.0s`, so the envelope and record assertions are never reached and nothing of the event can be graded.

Note: this is the same missing path that the already-open per-service issues for sns, logs, memorydb, personalize, servicediscovery, keyspaces, kafkaconnect, iotsitewise, entityresolution, elasticache and elasticbeanstalk describe (e.g. 20261229T120216Z-cloudtrail-events-sns-a-createtopic-api-call-recorded.md); none of those carries the Amazon MQ replay key, so this cause is net-new for `aws.amazonmq`.

Why: every CloudTrail-driven automation — compliance rules, security detections, audit fan-out, change notification — depends on API calls reappearing on the default bus as events. Against the emulator a rule built on `aws.amazonmq` never fires, so the account's trail has no observable effect and a client waiting on that delivery hangs until its own timeout instead of receiving an event.

Fix: the CloudTrail trail's management-event recording path for the Amazon MQ event source and the republication of trail records onto the default EventBridge bus (the trail delivery component plus the default-bus ingestion that turns a trail record into an `AWS API Call via CloudTrail` event with source `aws.amazonmq`).

Traces: cloudtrail__events__mq.create-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event (timed out at 60.0s with nothing delivered).

## Evidence
Failing check: [mismatch] cloudtrail__events__mq.create-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Detail: "Check timed out after 60.0s".

Expected: one message on the rule's SQS target whose body is an event with source `aws.amazonmq`, detail-type `AWS API Call via CloudTrail`, and a `detail` whose `eventSource`/`eventName` are `amazonmq.amazonaws.com`/`CreateConfiguration`, `eventType` `AwsApiCall`, `eventCategory` `Management`, `managementEvent` true, `readOnly` false, and whose `responseElements` repeat the created configuration (`id`, `arn`, `name`, lowercased `authenticationStrategy`, `latestRevision.revision` = 1).

Actual: the queue stays empty. The check's phase journal shows it stopped in the `trigger` phase — its only unbounded wait, which fires CreateConfiguration (up to ATTEMPTS=5 times, each under a POLL_S=45 s budget) and drains the queue for a matching event. No event with a `detail.requestParameters.name` from this run ever arrived, so the `far_end` envelope and record assertions never executed.

The trigger operation itself is not the blocker: services/service-com-amazonaws-mq-mq/src/ops/create_configuration.rs carries no `SCAFFOLDED, NOT IMPLEMENTED` marker and contains a real handler that mints the configuration id, ARN and first revision — a 501 would have failed the check in seconds with a ClientError rather than exhausting the 60 s budget.

## Steps to Reproduce
1. Create a trail logging management events for the account and start logging.
2. Create an SQS queue and set its policy to allow `sqs:SendMessage` for principal `events.amazonaws.com` with `aws:SourceArn` equal to the rule ARN created next.
3. Put a default-bus rule with the pattern {"source": ["aws.amazonmq"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventSource": ["amazonmq.amazonaws.com"], "eventName": ["CreateConfiguration"], "requestParameters": {"name": [{"prefix": "<run-unique prefix>"}]}}} and add the queue as its only target (PutTargets must report FailedEntryCount 0).
4. Call mq.create_configuration(Name="<run-unique prefix>-0", EngineType="ACTIVEMQ", EngineVersion="5.18") and note the returned Id, Arn, AuthenticationStrategy and LatestRevision.Revision.
5. Poll the queue with ReceiveMessage. AWS delivers one `AWS API Call via CloudTrail` event whose detail.requestParameters.name is the configuration name and whose responseElements repeat the returned id/arn/name/authenticationStrategy and latestRevision.revision 1; the emulator delivers nothing and the wait expires.
