Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__keyspaces.create-keyspace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__keyspaces.create-keyspace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|return
Issue-Finder-Service: com.amazonaws.keyspaces#KeyspacesService
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.keyspaces#KeyspacesService
Issue-Commit: 9482deede1daa983283bb5217171a12bcdc9a2cf

# cloudtrail__events__keyspaces: a CreateKeyspace recorded by the account's trail never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `9482deede1daa983283bb5217171a12bcdc9a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKeyspace

## Description
Cause 1 of 1: no CloudTrail-sourced EventBridge event is ever delivered for a Keyspaces management call, so the CloudTrail -> EventBridge path for eventSource aws.cassandra produces nothing.
AWS: recorded behavior only (https://docs.aws.amazon.com/keyspaces/latest/devguide/logging-using-cloudtrail.html, https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-service-event-cloudtrail.html). With a logging trail in the account, a CreateKeyspace call is handed to the default event bus (best effort, seconds to minutes) as an event whose source is `aws.cassandra`, detail-type `AWS API Call via CloudTrail`, version `0`, account = the caller's account, region = the call's Region, with a non-empty id and a Z-suffixed time; detail carries eventSource cassandra.amazonaws.com, eventName CreateKeyspace, eventType AwsApiCall, eventCategory Management, managementEvent true, readOnly false, recipientAccountId, a userIdentity of the caller's type/accountId, a non-empty sourceIPAddress, and requestParameters whose rawquery is the CQL statement the call ran (containing `CREATE KEYSPACE "<keyspaceName>"` and `'class': 'SingleRegionStrategy'`) with no responseElements. A default-bus rule matching that source/detail-type/eventName then forwards it to its SQS target.
Emulator: nothing is ever received on the rule's queue — the check exhausts its budget and is reported as `Check timed out after 60.0s` with no event delivered, even though PutRule/PutTargets were accepted (FailedEntryCount 0) and the keyspace was created. This is the same absence as the event-history gap filed for this service's sibling checks: the emulator publishes no cassandra.amazonaws.com management event anywhere, so nothing can be routed.
Why: any event-driven integration that reacts to Keyspaces control-plane activity (rules forwarding to SQS/Lambda/Step Functions) never fires against the emulator, so the entire automation path is untestable and silently dead.
Fix: the Keyspaces control-plane audit emission plus the CloudTrail -> EventBridge default-bus delivery for recorded management events, so an accepted CreateKeyspace is published as an `AWS API Call via CloudTrail` event with source aws.cassandra and a detail.requestParameters.rawquery carrying the CQL statement. Related open issues for other sources (not covering aws.cassandra): 20261207T160746Z-cloudtrail-dynamodb-events-sqs-no-cloudtrail-management-event.md, 20261229T120216Z-cloudtrail-events-sns-a-createtopic-api-call-recorded.md, 20261229T112424Z-cloudtrail-events-personalize-no-aws-api-call-via-cloudtrail-event-for.md.
Traces: cloudtrail__events__keyspaces.create-keyspace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Expected: within the delivery budget, one SQS message on the rule's target queue holding an event with source 'aws.cassandra', detail-type 'AWS API Call via CloudTrail', version '0', account/region of the call, and detail {eventSource: 'cassandra.amazonaws.com', eventName: 'CreateKeyspace', eventType: 'AwsApiCall', eventCategory: 'Management', managementEvent: true, readOnly: false, requestParameters.rawquery containing 'CREATE KEYSPACE "<name>"' and "'class': 'SingleRegionStrategy'", no responseElements}.
Actual: no message ever arrives; the check ends as `Error: Check timed out after 60.0s`. The rule and target themselves were accepted (PutRule returned the expected rule ARN, PutTargets returned FailedEntryCount 0), so the gap is the event, not the rule plumbing.

## Steps to Reproduce
1. Ensure a logging CloudTrail trail exists for the account.
2. Create an SQS queue, allow events.amazonaws.com to send to it, PutRule on the default bus with an event pattern on source 'aws.cassandra' / detail-type 'AWS API Call via CloudTrail' / detail.eventName 'CreateKeyspace', and PutTargets with the queue.
3. Call keyspaces CreateKeyspace(keyspaceName=<name>, tags=[...]).
4. Poll ReceiveMessage on the queue for the delivery window — expect one 'AWS API Call via CloudTrail' event naming the keyspace; observe none at all.
