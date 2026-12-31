Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__servicediscovery.create-http-namespace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__servicediscovery.create-http-namespace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|return
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: fe7da336c1c314e40ce50cd44bf151aba2cf67ea

# cloudtrail__events__servicediscovery: a Cloud Map CreateHttpNamespace call still never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `fe7da336c1c314e40ce50cd44bf151aba2cf67ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHttpNamespace

## Description
Cause 1 of 1: the CloudTrail-to-EventBridge management-event path still produces nothing for Cloud Map (Service Discovery). The resolved issue 20261229T164716Z-cloudtrail-events-servicediscovery-a-cloud-map-createhttpnamespace-call.md claimed this exact path fixed; the replayed check behaves exactly as it did before (nothing is delivered, the check is cut at its budget), so that fix did not land and this is the same defect, not a new one.

AWS: the CloudTrail republication of a management event onto the default event bus is not described by any Smithy model (recorded behavior only; the check cites https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-service-event-cloudtrail.html, https://docs.aws.amazon.com/awscloudtrail/latest/userguide/cloudtrail-event-reference-record-contents.html and https://docs.aws.amazon.com/cloud-map/latest/dg/logging-using-cloudtrail.html). With a trail logging management events for the account, a servicediscovery:CreateHttpNamespace call is recorded by CloudTrail with eventSource `servicediscovery.amazonaws.com` and republished on the account's default bus as one event whose envelope is source `aws.servicediscovery`, detail-type `AWS API Call via CloudTrail`, version `0`, the caller's account and region, a non-empty id, a Z-suffixed time and an empty `resources` list. Its `detail` is the trail record: eventSource `servicediscovery.amazonaws.com`, eventName `CreateHttpNamespace`, awsRegion = the call's region, recipientAccountId = the caller's account, eventType `AwsApiCall`, eventCategory `Management`, managementEvent true, readOnly false, a `<major>.<minor>` eventVersion, non-empty eventID and a Z-suffixed eventTime, userIdentity whose type matches the caller's STS principal kind and whose accountId is the caller's, a non-empty sourceIPAddress, no errorCode/errorMessage for an accepted write, `requestParameters` carrying the submitted `name` and `description`, and `responseElements` carrying `{"operationId": <the OperationId CreateHttpNamespace returned>}`. A default-bus rule matching that source, detail-type and detail.eventName/requestParameters.name delivers it to its SQS target inside the propagation window.

Emulator: nothing arrives at all. The check wires the queue, the queue policy admitting events.amazonaws.com, the default-bus rule and its target, then fires CreateHttpNamespace up to 5 times and drains the queue; no message is ever received and the check is cut at the 60 s budget, so neither the envelope nor any detail member can be graded.

Why: every CloudTrail-driven automation — compliance rules, security detections, audit fan-out, approval workflows triggered by a namespace being created — depends on the API call reappearing on the default bus. Against the emulator such a rule never fires, so the account's trail has no observable effect on EventBridge and an application that routes on `AWS API Call via CloudTrail` silently never runs.

Fix: the CloudTrail management-event recording path for the Service Discovery crate, plus the default-bus ingestion that turns a recorded trail record into an 'AWS API Call via CloudTrail' event (envelope + detail as above, including responseElements.operationId) and matches it against default-bus rules.

This is the same root cause family as the open issues 20261229T164716Z-cloudtrail-events-logs-a-cloudwatch-logs-createloggroup-call.md, 20261229T164716Z-cloudtrail-events-memorydb-a-memorydb-createparametergroup-call-never.md and 20261229T135431Z-cloudtrail-events-mq-an-amazon-mq-createconfiguration-recorded.md, but none of those covers the Service Discovery event source; the suite did not mark this check as owned by any of them.

Traces: cloudtrail__events__servicediscovery.create-http-namespace-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Verdict [mismatch], detail: `Check timed out after 60.0s`.

The check's only unbounded wait is its trigger phase (`_deliver`): it calls `servicediscovery.create_http_namespace(Name=<run-unique name>, Description=<check>, Tags=[...])` and then drains the rule's SQS target looking for an event whose `detail.requestParameters.name` is one of this run's names. Five triggers and the whole 60 s budget elapsed with the queue empty, so the far_end assertions were never reached.

Expected: exactly one SQS message carrying the republished CloudTrail event — envelope source `aws.servicediscovery`, detail-type `AWS API Call via CloudTrail`, version `0`, resources `[]`; detail with eventSource `servicediscovery.amazonaws.com`, eventName `CreateHttpNamespace`, eventType `AwsApiCall`, eventCategory `Management`, managementEvent true, readOnly false, `requestParameters.name` = the submitted namespace name (a per-run value), `requestParameters.description` = the submitted description, and `responseElements` = {"operationId": <the OperationId the create returned>} (a per-run value).
Actual: no message at all within the budget; the queue held 0 messages of any (source, detail-type).

The resolved issue 20261229T164716Z-cloudtrail-events-servicediscovery-a-cloud-map-createhttpnamespace-call.md recorded the identical symptom for the identical check key, so the behavior is unchanged since it was closed.

## Steps to Reproduce
1. Create a trail logging management events for the account and call StartLogging.
2. Create an SQS queue and set its policy to allow events.amazonaws.com sqs:SendMessage with aws:SourceArn equal to the rule ARN below.
3. PutRule on the default bus with the pattern {"source": ["aws.servicediscovery"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventSource": ["servicediscovery.amazonaws.com"], "eventName": ["CreateHttpNamespace"], "requestParameters": {"name": [{"prefix": "<run prefix>"}]}}} and PutTargets with the queue ARN (FailedEntryCount must be 0).
4. Call servicediscovery.CreateHttpNamespace(Name="<run prefix>-0", Description="<any>", Tags=[...]) and keep the returned OperationId.
5. Poll the queue with ReceiveMessage: AWS delivers one message whose body is the 'AWS API Call via CloudTrail' event for the call, with detail.requestParameters.name equal to the name sent and detail.responseElements.operationId equal to the OperationId returned in step 4. The emulator delivers nothing, and the check is killed by its 60 s budget.
