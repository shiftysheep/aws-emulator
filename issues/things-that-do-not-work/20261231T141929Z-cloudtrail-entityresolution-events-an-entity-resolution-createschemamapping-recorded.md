Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__entityresolution__events.create-schema-mapping-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__entityresolution__events.create-schema-mapping-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_deliver#2|Timeout|time.sleep(1)
Issue-Finder-Service: com.amazonaws.entityresolution#AWSVeniceService
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.entityresolution#AWSVeniceService com.amazonaws.eventbridge#AWSEvents
Issue-Commit: e1bab1fab8db587d4b04b67c93c7a3cd950e1987

# cloudtrail__entityresolution__events: an Entity Resolution CreateSchemaMapping recorded by the account's trail still never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `e1bab1fab8db587d4b04b67c93c7a3cd950e1987`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchemaMapping

## Description
Cause 1 of 1: the CloudTrail -> EventBridge management-event republishing path produces nothing for Entity Resolution, so a default-bus rule matching an entityresolution API call never fires. Failing check: cloudtrail__entityresolution__events.create-schema-mapping-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

NOTE: open issue 20261229T164716Z-cloudtrail-entityresolution-events-an-entity-resolution-createschemamapping-call.md describes the same symptom for this same check, but the replay report did NOT mark this check as OWNED by it (its Issue-Key pins a '_drain#2|Timeout|msgs = sqs.receive_message(' frame that this run's verdict does not carry), so the failure is re-filed here and that issue is named rather than assumed to cover it. If a fixer closes both, they are one root cause.

AWS: with a trail logging management events for the account, an entityresolution:CreateSchemaMapping call is recorded by CloudTrail under eventSource 'entityresolution.amazonaws.com' and republished on the account's default event bus as an event whose envelope is source 'aws.entityresolution', detail-type 'AWS API Call via CloudTrail', version '0', account = the caller's account id, region = the call's region, with a non-empty string id and a Z-suffixed time, and whose detail is the CloudTrail record: eventSource 'entityresolution.amazonaws.com', eventName 'CreateSchemaMapping', awsRegion = the call's region, recipientAccountId = the caller's account, eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, a <major>.<minor> eventVersion, non-empty eventID and Z-suffixed eventTime, userIdentity (type matching the caller's STS principal kind, accountId = the caller's), a non-empty sourceIPAddress, requestParameters carrying the request's schemaName and description, and responseElements carrying the API's own reply. Smithy (com.amazonaws.entityresolution#AWSVeniceService): CreateSchemaMapping POST /schemas -> 200 with required members schemaName, schemaArn, description, mappedInputFields — those four are exactly what the trail record's responseElements must repeat. The envelope/record field set itself is recorded behavior only (the check cites the EventBridge 'service event via CloudTrail' guide, the Entity Resolution CloudTrail guide and the CloudTrail record-contents reference); no error code or non-2xx status is involved, the call succeeds and only the downstream delivery is missing.

Emulator: nothing is ever delivered. The check stands up an SQS queue with a policy admitting events.amazonaws.com for the rule ARN, puts a default-bus rule on {source: [aws.entityresolution], detail-type: [AWS API Call via CloudTrail], detail: {eventSource, eventName, requestParameters.schemaName prefix}}, puts the queue as its target (FailedEntryCount 0), then fires CreateSchemaMapping up to 5 times and drains the queue after each. No message matching the pattern — in fact no message at all — arrives, and the check is cut by the runner at its 60 s budget inside the trigger phase, so the far_end envelope and detail assertions are never graded.

Why: every CloudTrail-driven automation built on EventBridge (compliance rules, security detections, audit fan-out, change notification) depends on management API calls reappearing on the default bus. Against the emulator such a rule never fires, the trail has no observable effect on EventBridge, and a client waiting on that delivery hangs until its own timeout instead of receiving the event within the propagation window.

Fix: the CloudTrail management-event recording path for the Entity Resolution service crate (so a CreateSchemaMapping is captured as a trail record with the members above, including responseElements built from the operation's own output shape), plus the default-bus ingestion in the EventBridge crate that wraps a trail record into an 'AWS API Call via CloudTrail' envelope and evaluates it against default-bus rules and their targets.

Traces: cloudtrail__entityresolution__events.create-schema-mapping-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Verdict: mismatch. Detail: `Check timed out after 60.0s`.

The check's phases are (wire, trigger, far_end). The wire phase succeeded: the queue was created, PutRule returned the expected rule ARN and PutTargets reported FailedEntryCount 0. The run was killed in the trigger phase, whose only unbounded wait is `_deliver` -> `_drain` polling the rule's SQS target with ReceiveMessage.

Expected: at least one SQS message whose body is the republished CloudTrail event — source 'aws.entityresolution', detail-type 'AWS API Call via CloudTrail', detail.eventSource 'entityresolution.amazonaws.com', detail.eventName 'CreateSchemaMapping', detail.requestParameters.schemaName = the run-unique schema name, detail.responseElements = {schemaName, schemaArn, description, mappedInputFields} as returned by the API call.
Actual: zero messages on the queue across all trigger attempts; the trigger phase never completes, so no envelope or record member can be compared.

## Steps to Reproduce
1. Create a trail logging management events for the account and call StartLogging.
2. Create an SQS queue and set its policy to allow sqs:SendMessage for Principal Service events.amazonaws.com with Condition ArnEquals aws:SourceArn = the rule ARN below.
3. PutRule on the default bus with EventPattern {"source": ["aws.entityresolution"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventSource": ["entityresolution.amazonaws.com"], "eventName": ["CreateSchemaMapping"], "requestParameters": {"schemaName": [{"prefix": "<run prefix>"}]}}}, then PutTargets with the queue as the single target.
4. Call entityresolution.create_schema_mapping(schemaName="<run prefix>-0", description=..., mappedInputFields=[{fieldName: id, type: UNIQUE_ID}, {fieldName: label, type: STRING, matchKey: label}]).
5. Poll the queue with ReceiveMessage. AWS delivers one message carrying the republished CloudTrail event whose detail.requestParameters.schemaName is that name; the emulator delivers nothing and the poll runs to its budget.
