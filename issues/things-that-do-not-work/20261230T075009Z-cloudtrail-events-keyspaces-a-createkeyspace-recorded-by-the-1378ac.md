Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__keyspaces.create-keyspace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__keyspaces.create-keyspace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_deliver#2|Timeout|raise AssertionError(
Issue-Finder-Service: com.amazonaws.keyspaces#KeyspacesService
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.keyspaces#KeyspacesService
Issue-Commit: 7d834ee58d779f565b8551e82c99654b2833e702

# cloudtrail__events__keyspaces: a CreateKeyspace recorded by the account's trail still never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `7d834ee58d779f565b8551e82c99654b2833e702`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKeyspace

## Description
Cause 1 of 1: no CloudTrail-sourced EventBridge event is ever delivered for a Keyspaces management call, so the CloudTrail -> EventBridge default-bus path for source `aws.cassandra` produces nothing and the delivery check never reaches a verdict (it is killed by the run budget).

AWS: the Smithy model describes the control-plane call only (keyspaces CreateKeyspace: input keyspaceName @required, @length 1-48, @pattern ^[a-zA-Z0-9][a-zA-Z0-9_]{0,47}$, optional tags; output resourceArn; errors AccessDeniedException/403, ConflictException/409, ServiceQuotaExceededException/402, ValidationException/400, InternalServerException/500) and says nothing about auditing or event delivery, so for the delivery itself this is recorded behavior only (https://docs.aws.amazon.com/keyspaces/latest/devguide/logging-using-cloudtrail.html, https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-service-event-cloudtrail.html, https://docs.aws.amazon.com/awscloudtrail/latest/userguide/cloudtrail-event-reference-record-contents.html). With a logging trail in the account, an accepted CreateKeyspace is handed to the default event bus (best effort, seconds to minutes) as an event with source `aws.cassandra`, detail-type `AWS API Call via CloudTrail`, version `0`, account = the caller's account, region = the call's Region, a non-empty id and a Z-suffixed time; its detail carries eventSource `cassandra.amazonaws.com`, eventName `CreateKeyspace`, eventType `AwsApiCall`, eventCategory `Management`, managementEvent true, readOnly false, recipientAccountId = the caller's account, eventVersion matching `\d+\.\d+`, non-empty eventID/eventTime, a userIdentity whose type matches the caller's STS ARN kind and whose accountId is the caller's, a non-empty sourceIPAddress, and requestParameters.rawquery holding the CQL statement the call ran (the fixed text `CREATE KEYSPACE "<keyspaceName>"` plus `'class': 'SingleRegionStrategy'`, where <keyspaceName> is the name taken from the request) with no responseElements. A default-bus rule matching that source/detail-type/eventName then forwards the event to its SQS target. These are the template's fixed parts; the keyspace name, account, region, ids and timestamps are values from the request and from state, never literals of one run.

Emulator: nothing ever arrives on the rule's target queue. PutRule returned the expected rule ARN and PutTargets returned FailedEntryCount 0, and the keyspace itself was created, but no event with source `aws.cassandra` (or any other source) is ever received, so the check drains an empty queue until the runner stops it and the replay reports `Check timed out after 60.0s`. This is the same absence as the event-history gap this service's sibling checks hit: the emulator publishes no cassandra.amazonaws.com management record anywhere, so there is nothing for EventBridge to route.

Why: any event-driven integration that reacts to Keyspaces control-plane activity — a default-bus rule forwarding CreateKeyspace/CreateTable/DropKeyspace to SQS, Lambda or Step Functions — never fires against the emulator. The automation path is silently dead rather than failing loudly, so a client cannot develop or test it at all.

Fix: the Keyspaces control-plane audit emission together with the CloudTrail -> EventBridge default-bus delivery of recorded management events, so an accepted CreateKeyspace is published as an `AWS API Call via CloudTrail` event with source `aws.cassandra` and a detail.requestParameters.rawquery carrying the CQL statement — i.e. the keyspaces control-plane handlers' audit hook plus the CloudTrail-to-default-bus publisher, not the EventBridge rule/target state (PutRule and PutTargets already behave).

NOTE: the open issue 20261229T131840Z-cloudtrail-events-keyspaces-a-createkeyspace-recorded-by-the.md describes this same path but does not carry this failing check's replay key, so it does not close this check; the replay still reports the failure. Related open issues for other sources (none covering aws.cassandra): 20261229T131840Z-cloudtrail-keyspaces-no-cassandra-amazonaws-com-audit-record.md (event-history side of the same absence), 20261207T160746Z-cloudtrail-dynamodb-events-sqs-no-cloudtrail-management-event.md, 20261229T120216Z-cloudtrail-events-sns-a-createtopic-api-call-recorded.md, 20261229T112424Z-cloudtrail-events-personalize-no-aws-api-call-via-cloudtrail-event-for.md.

Traces: cloudtrail__events__keyspaces.create-keyspace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Expected: within the delivery budget, one SQS message on the rule's target queue holding an event with source 'aws.cassandra', detail-type 'AWS API Call via CloudTrail', version '0', the caller's account and the call's region, and detail {eventSource: 'cassandra.amazonaws.com', eventName: 'CreateKeyspace', eventType: 'AwsApiCall', eventCategory: 'Management', managementEvent: true, readOnly: false, recipientAccountId: <caller account>, requestParameters.rawquery containing 'CREATE KEYSPACE "<keyspaceName>"' and "'class': 'SingleRegionStrategy'", and no responseElements}.

Actual: no message of any source/detail-type ever arrives on the queue. The check's wire phase succeeded (PutRule returned the expected arn:<partition>:events:<region>:<account>:rule/<name>, PutTargets returned FailedEntryCount 0) and CreateKeyspace was accepted, but the trigger phase polls a permanently empty queue and the replay ends with `Error: Check timed out after 60.0s` — no delivery, no envelope, no record. The gap is the absence of the event, not the rule plumbing.

## Steps to Reproduce
1. Ensure a logging CloudTrail trail exists for the account.
2. Create an SQS queue and set a queue policy allowing events.amazonaws.com sqs:SendMessage with aws:SourceArn equal to the rule ARN about to be created.
3. PutRule on the default event bus with an event pattern on source ['aws.cassandra'], detail-type ['AWS API Call via CloudTrail'], detail.eventSource ['cassandra.amazonaws.com'], detail.eventName ['CreateKeyspace'] and a prefix match on detail.requestParameters.keyspaceName; PutTargets with the queue (observe FailedEntryCount 0).
4. Call keyspaces CreateKeyspace(keyspaceName=<name>, tags=[{key,value}]).
5. Poll ReceiveMessage on the queue through the delivery window (repeating the create a few times to cover a slow delivery) — expect one 'AWS API Call via CloudTrail' event naming the keyspace; observe zero messages until the run budget is exhausted.
