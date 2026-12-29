Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# No "AWS API Call via CloudTrail" event for a Personalize CreateSchema ever reaches a default-bus EventBridge rule, so the CloudTrail→EventBridge delivery never happens

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchema

## Description
Cause 1 of 1: a management API call recorded by the account's trail is never delivered to the default event bus, so a rule matching it never fires.

AWS: a trail that logs management events hands each read/write API call to EventBridge on the default bus as an event with source "aws.personalize", detail-type "AWS API Call via CloudTrail", version "0", the caller's account and region, and a detail that is the CloudTrail record itself (eventSource "personalize.amazonaws.com", eventName "CreateSchema", awsRegion, recipientAccountId, eventType "AwsApiCall", eventCategory "Management", managementEvent true, readOnly false, eventID/eventTime, userIdentity, sourceIPAddress and requestParameters carrying the request's `name`), with `resources` empty for this call. Recorded behavior only for the latency: CloudTrail delivers management events to EventBridge on a best-effort basis within seconds to minutes. References the check cites: Personalize logging-using-cloudtrail, EventBridge eb-service-event-cloudtrail, CloudTrail event-reference-record-contents.

Emulator: with a trail created, a default-bus rule whose pattern names source aws.personalize / detail-type "AWS API Call via CloudTrail" / detail.eventSource personalize.amazonaws.com / detail.eventName CreateSchema / detail.requestParameters.name prefix, and an SQS target, the queue receives no matching message: the check never gets past its delivery wait and is killed at the harness's 60 s per-check cap ("Check timed out after 60.0s"), so neither the envelope nor the CloudTrail record is ever observable. Nothing in the replay shows a CreateSchema-sourced event on the bus at all.

Why: any client that reacts to control-plane API activity through EventBridge (audit automation, drift detection, security response rules keyed on "AWS API Call via CloudTrail") sees no events whatsoever against this emulator — the rule matches nothing and the downstream target is never invoked, so the whole CloudTrail→EventBridge integration silently does nothing instead of failing loudly.

Fix: the CloudTrail management-event delivery path and its EventBridge default-bus publication (the component that turns a recorded management API call into a default-bus event), plus the Personalize control plane's emission of CreateSchema into the trail — the event must carry the envelope and CloudTrail record members listed above so a default-bus rule can match on them.

Traces: cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Expected: within seconds of CreateSchema, the SQS target of a default-bus rule holds an event with source="aws.personalize", detail-type="AWS API Call via CloudTrail", version="0", resources=[], and detail.eventSource="personalize.amazonaws.com", detail.eventName="CreateSchema", detail.eventType="AwsApiCall", detail.eventCategory="Management", detail.managementEvent=true, detail.readOnly=false, detail.requestParameters.name=<the schema name just created>.
Actual: no matching message is ever delivered; the check never leaves its delivery wait and is terminated by the 60 s per-check cap — "Error: Check timed out after 60.0s".

## Steps to Reproduce
1. Create a CloudTrail trail that logs management events.
2. Create an EventBridge rule on the default bus with pattern {"source":["aws.personalize"],"detail-type":["AWS API Call via CloudTrail"],"detail":{"eventSource":["personalize.amazonaws.com"],"eventName":["CreateSchema"]}} and an SQS queue target.
3. Call personalize CreateSchema(name=<unique>, schema=<minimal Interactions avro schema>).
4. Poll the queue — no message with that source/detail-type arrives.
