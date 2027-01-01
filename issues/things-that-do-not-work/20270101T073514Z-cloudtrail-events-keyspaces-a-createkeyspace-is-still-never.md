Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__keyspaces.create-keyspace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__keyspaces.create-keyspace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|return
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.keyspaces#KeyspacesService
Issue-Commit: ee9277d7b01888a1e409aed5bc80b83243d07b45

# cloudtrail__events__keyspaces: a CreateKeyspace is still never delivered to a default-bus rule as an 'AWS API Call via CloudTrail' event with source aws.cassandra

> _Note: this issue was identified against the code base at commit `ee9277d7b01888a1e409aed5bc80b83243d07b45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKeyspace

## Description
Cause 1 of 1: no CloudTrail-sourced EventBridge event is ever published for a Keyspaces management call, so a default-bus rule matching source `aws.cassandra` never fires and the delivery check reaches no verdict — it is killed by the run budget.

AWS: recorded behavior only for the delivery itself; the Smithy model describes only the control-plane call (keyspaces CreateKeyspace: keyspaceName @required @length 1-48 @pattern ^[a-zA-Z0-9][a-zA-Z0-9_]{0,47}$, optional tags @length 1-60, optional replicationSpecification; output resourceArn @required @pattern ^arn:(aws[a-zA-Z0-9-]*):cassandra:.+; errors AccessDeniedException/403, ConflictException/409, ServiceQuotaExceededException/402, ValidationException/400, InternalServerException/500) and says nothing about event delivery (https://docs.aws.amazon.com/keyspaces/latest/devguide/logging-using-cloudtrail.html, https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-service-event-cloudtrail.html). With a logging trail in the account, an accepted CreateKeyspace is handed to the default event bus (best effort) as an event with source `aws.cassandra`, detail-type `AWS API Call via CloudTrail`, version `0`, account = the caller's account, region = the call's Region, a non-empty id and a Z-suffixed time; its detail carries eventSource `cassandra.amazonaws.com`, eventName `CreateKeyspace`, eventType `AwsApiCall`, eventCategory `Management`, managementEvent true, readOnly false, recipientAccountId = the caller's account, a non-empty eventID/eventTime, a userIdentity matching the caller, a non-empty sourceIPAddress and requestParameters naming the keyspace from the request, with no responseElements. A default-bus rule whose pattern matches that source/detail-type/eventName forwards the event to its SQS target. Those are the template's fixed parts; the keyspace name, account, region, ids and timestamps are values from the request and from state, never literals of one run.

Emulator: nothing ever arrives on the rule's target queue. The wire phase succeeds — PutRule returns the expected arn:<partition>:events:<region>:<account>:rule/<name> and PutTargets returns FailedEntryCount 0 — and CreateKeyspace is accepted, but the trigger phase drains a permanently empty queue and the replay ends with `Check timed out after 60.0s`: no event of any source is delivered. This is the EventBridge side of the same absence as the Keyspaces event-history gaps; the management record now reaches event history, but it is never republished onto the default bus.

Why: any event-driven integration that reacts to Keyspaces control-plane activity — a default-bus rule forwarding CreateKeyspace/CreateTable/DropKeyspace to SQS, Lambda or Step Functions — never fires against the emulator. The rule and target are accepted, so the automation path looks healthy and is silently dead instead of failing loudly, and a client cannot develop or test it at all.

Fix: the CloudTrail-to-default-bus publisher for recorded management events (and the Keyspaces audit hook that feeds it) — a recorded cassandra.amazonaws.com management event must be published to the default bus as an `AWS API Call via CloudTrail` event with source `aws.cassandra`, so a matching rule's target receives it. The EventBridge rule/target state itself already behaves (PutRule and PutTargets are correct).

NOTE: the open issue 20261230T075009Z-cloudtrail-events-keyspaces-a-createkeyspace-recorded-by-the-1378ac.md (and, before it, 20261229T131840Z-cloudtrail-events-keyspaces-a-createkeyspace-recorded-by-the.md) describes this same path, but neither carries this failing check's current replay key, so neither closes it — the replay still reports the failure. Related open issues for other sources: 20261229T131840Z-cloudtrail-keyspaces-no-cassandra-amazonaws-com-audit-record.md, 20261207T160746Z-cloudtrail-dynamodb-events-sqs-no-cloudtrail-management-event.md, 20261229T120216Z-cloudtrail-events-sns-a-createtopic-api-call-recorded.md.

Traces: cloudtrail__events__keyspaces.create-keyspace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Expected: within the delivery window, one SQS message on the rule's target queue holding an event with source 'aws.cassandra', detail-type 'AWS API Call via CloudTrail', version '0', account = the caller's account, region = the call's Region, and detail {eventSource: 'cassandra.amazonaws.com', eventName: 'CreateKeyspace', eventType: 'AwsApiCall', eventCategory: 'Management', managementEvent: true, readOnly: false, recipientAccountId: <caller account>, requestParameters naming the keyspace from the request, no responseElements}.

Actual: no message of any source or detail-type ever arrives. PutRule returned the expected rule ARN, PutTargets returned FailedEntryCount 0 and CreateKeyspace was accepted, but the queue stays empty and the replay reports `Error: Check timed out after 60.0s` — no delivery, no envelope, no record.

## Steps to Reproduce
1. Ensure a logging CloudTrail trail exists for the account.
2. Create an SQS queue and set a queue policy allowing events.amazonaws.com sqs:SendMessage with aws:SourceArn equal to the rule ARN about to be created.
3. PutRule on the default event bus with an event pattern on source ['aws.cassandra'], detail-type ['AWS API Call via CloudTrail'], detail.eventSource ['cassandra.amazonaws.com'] and detail.eventName ['CreateKeyspace']; PutTargets with that queue (observe FailedEntryCount 0).
4. Call keyspaces CreateKeyspace(keyspaceName=<name>, tags=[{key,value}]).
5. Poll ReceiveMessage on the queue through the delivery window (repeating the create to cover a slow delivery) — expect one 'AWS API Call via CloudTrail' event naming the keyspace; observe zero messages until the run budget is exhausted.
