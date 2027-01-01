Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__mq.create-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__mq.create-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.mq#mq
Issue-Commit: d87306a18bc683ece37895db16ff8f84ba671883

# cloudtrail__events__mq: an Amazon MQ CreateConfiguration recorded by the account's trail never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `d87306a18bc683ece37895db16ff8f84ba671883`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfiguration

## Description
Cause 1 of 1: the CloudTrail -> EventBridge default-bus delivery path is not implemented for Amazon MQ management calls, so a rule matching source 'aws.amazonmq' / detail-type 'AWS API Call via CloudTrail' never fires and the check is killed by the 60 s runner cap with no verdict. Failing check id: cloudtrail__events__mq.create-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

AWS: a successful Amazon MQ control-plane write that the account's trail records is published by CloudTrail to the default event bus of the calling account and Region as an event whose envelope is source='aws.amazonmq', detail-type='AWS API Call via CloudTrail', version='0', account=<caller's account id>, region=<the call's Region>, with a non-empty string id, an ISO-8601 'time' ending in 'Z', and resources=[] for this record. Its detail is the CloudTrail record: eventSource='amazonmq.amazonaws.com', eventName='CreateConfiguration', awsRegion=<the call's Region>, recipientAccountId=<caller's account>, eventType='AwsApiCall', eventCategory='Management', managementEvent=true, readOnly=false, a dotted eventVersion (\d+\.\d+), non-empty eventID and eventTime (ending 'Z'), a userIdentity whose type matches the caller's STS ARN kind and whose accountId is the caller's, a non-empty sourceIPAddress, no errorCode/errorMessage for a successful write, requestParameters echoing the request (name, engineType), and responseElements echoing what the API returned. Smithy (services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json): CreateConfiguration POST /v1/configurations -> 200, input members Name (jsonName 'name', required), EngineType (jsonName 'engineType', required, enum), EngineVersion, Tags; output members Id ('id'), Arn ('arn'), Name ('name'), AuthenticationStrategy ('authenticationStrategy', enum), LatestRevision ('latestRevision' -> ConfigurationRevision), Created. The audit record's responseElements therefore carry id, arn, name, the lower-cased authenticationStrategy and latestRevision.revision=1 for a freshly created configuration. The EventBridge rule in the check also matches detail.requestParameters.name with a prefix matcher, so the record must carry requestParameters.name verbatim. The exact publication latency and the CloudTrail record's own field values beyond these shapes are recorded behavior only.

Emulator: the check wires the far end successfully — CreateQueue/GetQueueAttributes/SetQueueAttributes on SQS, PutRule on the default bus (its returned RuleArn matched), and PutTargets with FailedEntryCount 0 — then issues mq:CreateConfiguration repeatedly and drains the target queue. No message matching the rule's pattern ever arrives: the queue stays empty of 'AWS API Call via CloudTrail' events for source 'aws.amazonmq', so the poll loop never converges and the runner terminates the check at its 60 s budget ('Check timed out after 60.0s'), before the envelope and detail assertions are ever reached. Nothing in the emulator turns a recorded Amazon MQ management call into a default-bus event; the MQ handler records (at most) an audit entry and publishes nothing to EventBridge.

Why: every client that reacts to AWS API activity through EventBridge rather than by polling is silently broken for Amazon MQ. Automation that triggers on configuration/broker creation (tag enforcement, drift detection, compliance reactions, notification fan-out, Lambda/Step Functions targets) never runs, and because the bus accepts the rule and the target without complaint the failure is invisible: the client observes a healthy rule with zero invocations instead of an error. Any test or runbook asserting delivery hangs until its own timeout.

Fix: the CloudTrail-to-EventBridge publication path — the component that, after an audited management call is recorded for an account with a logging trail, wraps the CloudTrail record in the standard EventBridge envelope (source 'aws.<service>', detail-type 'AWS API Call via CloudTrail') and injects it into the account/Region default bus for rule matching. Amazon MQ's CreateConfiguration handler must feed that path with the record's requestParameters and responseElements (id, arn, name, authenticationStrategy lower-cased, latestRevision), since the rule matches on detail.eventSource, detail.eventName and detail.requestParameters.name.

Related open issues report the same missing delivery path for other event sources and do NOT cover Amazon MQ: 20261229T112424Z-cloudtrail-events-personalize-no-aws-api-call-via-cloudtrail-event-for.md, 20261229T120216Z-cloudtrail-events-sns-a-createtopic-api-call-recorded.md, 20261229T131152Z-cloudtrail-events-kafkaconnect-an-msk-connect-createworkerconfiguration-call.md, 20261229T131840Z-cloudtrail-events-keyspaces-a-createkeyspace-recorded-by-the.md, 20261229T132503Z-cloudtrail-elasticache-events-a-createcacheparametergroup-call-recorded-by.md, 20261207T160746Z-cloudtrail-dynamodb-events-sqs-no-cloudtrail-management-event.md.

Traces: cloudtrail__events__mq.create-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event (phase 2/3 'trigger').

## Evidence
Expected: within the rule's delivery window, the target SQS queue receives a message whose body is an event with source='aws.amazonmq', detail-type='AWS API Call via CloudTrail', version='0', account=<caller account>, region=<call Region>, resources=[], and detail.eventSource='amazonmq.amazonaws.com', detail.eventName='CreateConfiguration', detail.eventType='AwsApiCall', detail.eventCategory='Management', detail.managementEvent=true, detail.readOnly=false, detail.requestParameters.name=<the configuration name just created>, detail.requestParameters.engineType='ACTIVEMQ', detail.responseElements.{id,arn,name,authenticationStrategy,latestRevision.revision=1} equal to what CreateConfiguration returned, and no errorCode/errorMessage.

Actual: no such message is ever delivered. The wiring phase succeeds (PutRule returns the expected RuleArn; PutTargets returns FailedEntryCount=0), mq:CreateConfiguration returns 200 with Id/Arn/LatestRevision, and the queue is drained repeatedly with zero matching events. The check never reaches its own 'no ... event for this run reached the queue' assertion because it is cut off first: the suite reports `[mismatch] cloudtrail__events__mq.create-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event — Error: Check timed out after 60.0s`, i.e. the trigger phase polled to the runner's cap with an empty queue.

## Steps to Reproduce
1. Create a standard SQS queue and read its QueueArn via GetQueueAttributes.
2. Set a queue policy allowing events.amazonaws.com sqs:SendMessage on that queue, conditioned on aws:SourceArn = the rule ARN created below.
3. events:PutRule on the default bus with EventPattern {"source":["aws.amazonmq"],"detail-type":["AWS API Call via CloudTrail"],"detail":{"eventSource":["amazonmq.amazonaws.com"],"eventName":["CreateConfiguration"],"requestParameters":{"name":[{"prefix":"<run prefix>"}]}}} and events:PutTargets with the queue ARN as the single target (observe FailedEntryCount=0).
4. Call mq:CreateConfiguration with Name="<run prefix>-0", EngineType=ACTIVEMQ, EngineVersion=5.18 (returns 200 with Id, Arn, LatestRevision.Revision=1).
5. Poll sqs:ReceiveMessage on the queue. Expected: an 'AWS API Call via CloudTrail' event for source aws.amazonmq arrives. Actual: the queue stays empty indefinitely; the check is killed at the 60 s runner budget.

## Resolution

The cause as REPORTED — "Nothing in the emulator turns a recorded Amazon MQ management call into a
default-bus event; the MQ handler records (at most) an audit entry and publishes nothing to
EventBridge" — is fixed. Every control-plane call Amazon MQ serves is now recorded as a management
event of `amazonmq.amazonaws.com` (the name CloudTrail and EventBridge know the service by, which is
not the `mq` a request is addressed and signed under), and that record is what the account's
CloudTrail publishes onto the Region's default event bus as `AWS API Call via CloudTrail` with
`source` `aws.amazonmq`:

- `services/service-com-amazonaws-mq-mq/src/service/management_events.rs` states what this service
  contributes to each record (its event source, the Region and account the call was served for, the
  credential material its records withhold, and which of its 25 operations report state and which
  change it) and routes every modelled operation through the shared audit wrapper; `src/service.rs`
  wires that table into the definition the router resolves operations from.
- `services/service-com-amazonaws-mq-mq/tests/all/management_event_recording.rs` pins the records
  themselves over a table of served and refused calls of both kinds.
- `core/router/tests/all/cloudtrail_amazonmq_api_call_events.rs` drives the whole channel — Amazon
  MQ, CloudTrail, EventBridge and Amazon SQS over one engine — and reads the envelope and the record
  back off the rule's queue: `source` `aws.amazonmq`, `detail-type` `AWS API Call via CloudTrail`,
  `version` `0`, the account and Region, `resources` empty, and a `detail` carrying
  `eventSource`/`eventName`/`awsRegion`/`recipientAccountId`/`readOnly`/`eventCategory`/`eventType`/
  `managementEvent`, the `requestParameters.name` the rule's prefix matcher pins, and the
  `responseElements` (`id`, `arn`, `name`, the lower-cased `authenticationStrategy`,
  `latestRevision.revision`) the create answered. The whole suite runs in well under a second.

What remains is the recorded check's own PRECONDITION, which no AWS rule lets the emulator supply.
This channel exists only while a trail of the Region is logging management events — AWS documents a
trail with logging enabled as the requirement for an `AWS API Call via CloudTrail` event, and the
emulator pins exactly that in `core/router/tests/all/dynamodb_api_call_events.rs`
(`a_control_plane_call_publishes_nothing_while_no_trail_logs`). The recording was made in an account
that already had such a trail ("recorded by the account's trail"), and this check never creates one:
its wiring phase is the queue, the rule and the target, and nothing else. Against a fresh emulator
account there is therefore no trail to log the call, so nothing is published and the drain loop runs
to the harness cap — the `_drain#2|Timeout|msgs = sqs.receive_message(` key this report carries. With
that trail condition lifted in a throwaway local experiment (reverted; it would have contradicted the
pinned rule above), the check passes in full, its envelope and detail assertions included, which is
the measurement that the Amazon MQ leg is complete. A sibling check of the same family that DOES
create its trail (`cloudtrail__elasticbeanstalk__events`) is served by this same channel.
