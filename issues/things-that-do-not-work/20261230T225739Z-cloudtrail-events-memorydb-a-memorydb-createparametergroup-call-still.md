Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__memorydb.create-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__memorydb.create-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_deliver#2|Timeout|time.sleep(1)
Issue-Finder-Service: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.memorydb#AmazonMemoryDB
Issue-Commit: 4d0b814e01891b8044457a74306abaaddc08a34a

# cloudtrail__events__memorydb: a MemoryDB CreateParameterGroup call still never reaches a default-bus EventBridge rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `4d0b814e01891b8044457a74306abaaddc08a34a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateParameterGroup

## Description
Cause 1 of 1: the CloudTrail management-event -> EventBridge default-bus republication path produces nothing for MemoryDB, so a default-bus rule matching aws.memorydb API calls never fires.

Note: the open issue 20261229T164716Z-cloudtrail-events-memorydb-a-memorydb-createparametergroup-call-never.md describes the same path, but the replay harness did not mark this check as OWNED by it (its recorded replay key names a different stall frame), so this finding is filed separately and is grounded in a fresh failing replay. If that issue is still being worked, this one is its re-replayed confirmation under the current commit.

AWS: with a trail logging management events for the account, a memorydb:CreateParameterGroup call is recorded by CloudTrail under eventSource `memorydb.amazonaws.com`, eventName `CreateParameterGroup`, and is republished on the account's default event bus as an event with `source: "aws.memorydb"`, `detail-type: "AWS API Call via CloudTrail"`, `version: "0"`, the caller's account and region, a non-empty `id` and a Z-suffixed `time`. Its `detail` carries the trail record: `eventSource`, `eventName`, `awsRegion`, `recipientAccountId`, `eventType: "AwsApiCall"`, `eventCategory: "Management"`, `managementEvent: true`, `readOnly: false`, a `<major>.<minor>` `eventVersion`, non-empty `eventID`/`eventTime`, `userIdentity` (type derived from the caller's STS ARN kind, accountId = the caller's account), a non-empty `sourceIPAddress`, `requestParameters.parameterGroupName`/`.family` as submitted, and `responseElements.parameterGroup` echoing the API's own response under lower-camel member names (`aRN`, `name`, `family`, `description`). Smithy: CreateParameterGroup input ParameterGroupName/Family required, output member ParameterGroup (ARN, Name, Family, Description) — these are the values the record must echo. The envelope/detail-type/record-contents rules themselves are recorded behavior only (the check cites the EventBridge service-event-via-CloudTrail and CloudTrail record-contents guides); no fixed message text is at issue, every variable part above comes from the request, the caller's identity and the emulator's own CreateParameterGroup response.

Emulator: nothing is ever delivered. The check stands up an SQS queue with a policy admitting events.amazonaws.com for the rule ARN, puts a default-bus rule whose pattern is {source: [aws.memorydb], detail-type: [AWS API Call via CloudTrail], detail: {eventSource: [memorydb.amazonaws.com], eventName: [CreateParameterGroup], requestParameters.parameterGroupName: [{prefix: <run name>}]}}, attaches the queue as a target (accepted, FailedEntryCount 0), then calls CreateParameterGroup and drains the queue. No message matching the run ever appears; the check is killed by the runner's 60 s budget while still polling in its trigger phase, so the far_end envelope and detail assertions are never reached.

Why: any client building CloudTrail-driven automation — compliance rules, security detections, audit fan-out, change notification — relies on management API calls reappearing on the default bus so a rule can match them. Against the emulator such a rule never fires at all: the account's trail has no observable effect on EventBridge, so the automation silently does nothing and a test suite that asserts a reaction to an API call hangs rather than fails fast.

Fix: the CloudTrail management-event recording path for the MemoryDB handlers (CreateParameterGroup must emit a trail record), plus the EventBridge default-bus ingestion that converts a trail record into an 'AWS API Call via CloudTrail' event, fills its envelope and `detail` from the recorded call, and matches it against default-bus rules before delivering to their targets.

Traces: cloudtrail__events__memorydb.create-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Verdict mismatch, detail: `Check timed out after 60.0s`.

The only unbounded wait in the check is the trigger phase: it calls memorydb.create_parameter_group and then loops over sqs.receive_message on the rule's target queue (up to 5 triggers, 45 s poll each) until a message whose detail.requestParameters.parameterGroupName is one of this run's names appears. Nothing arrived, so the runner cut the check.

Expected: at least one SQS message on the rule's target queue carrying the republished CloudTrail event — source `aws.memorydb`, detail-type `AWS API Call via CloudTrail`, detail.eventSource `memorydb.amazonaws.com`, detail.eventName `CreateParameterGroup`, detail.eventType `AwsApiCall`, detail.eventCategory `Management`, detail.managementEvent true, detail.readOnly false, detail.requestParameters.parameterGroupName = the group just created and .family = the family submitted, detail.responseElements.parameterGroup = {aRN, name, family, description} of the group CreateParameterGroup returned.

Actual: zero messages for the whole budget; the queue held no aws.memorydb event of any detail-type, and the check never reached its envelope or detail assertions.

## Steps to Reproduce
1. Create a trail logging management events for the account and StartLogging on it.
2. Create an SQS standard queue and set its policy to allow Principal Service events.amazonaws.com the action sqs:SendMessage on the queue ARN, conditioned on aws:SourceArn = the rule ARN below.
3. PutRule on the default event bus with EventPattern {"source": ["aws.memorydb"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventSource": ["memorydb.amazonaws.com"], "eventName": ["CreateParameterGroup"]}} and PutTargets with the queue ARN (returns FailedEntryCount 0).
4. Call memorydb.CreateParameterGroup(ParameterGroupName=<run-unique name>, Family=memorydb_redis7, Description=<any>).
5. Poll sqs.ReceiveMessage on the queue. AWS delivers one message whose body is the republished CloudTrail event described above; the emulator delivers nothing for the full polling budget.
