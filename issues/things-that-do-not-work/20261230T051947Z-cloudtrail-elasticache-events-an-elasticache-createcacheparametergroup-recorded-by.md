Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_deliver#2|Timeout|time.sleep(1)
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.elasticache#AmazonElastiCacheV9 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cd37eae9db51bf4dfb43562f574002becbb0fafa

# cloudtrail__elasticache__events: an ElastiCache CreateCacheParameterGroup recorded by the account's trail still never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `cd37eae9db51bf4dfb43562f574002becbb0fafa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCacheParameterGroup

## Description
THIS BUNDLE CARRIES 1 CAUSE (Cause 1 of 1); it must be closed before submitting.

Cause 1 of 1 — a successful ElastiCache management call that the account's CloudTrail trail records is never delivered to an EventBridge default-bus rule as an 'AWS API Call via CloudTrail' event, so a check that waits for that event reaches no verdict inside its ceiling. Failing check: cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.
  AWS: recorded behavior only for the cross-service delivery — the Smithy models describe the calls, not the CloudTrail→EventBridge hand-off (Smithy: CreateCacheParameterGroup input CacheParameterGroupName/CacheParameterGroupFamily/Description all @required, output CacheParameterGroup: CacheParameterGroup; docs https://docs.aws.amazon.com/AmazonElastiCache/latest/dg/logging-using-cloudtrail.html and https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-service-event-cloudtrail.html). With a trail recording management events and a default-bus rule matching source 'aws.elasticache', detail-type 'AWS API Call via CloudTrail' and detail.eventSource 'elasticache.amazonaws.com' / detail.eventName 'CreateCacheParameterGroup', AWS delivers the call to the rule's target within seconds to minutes as an event whose envelope carries version '0', the caller's account and region, a non-empty id, a Z-suffixed time and resources [], and whose detail carries eventSource, eventName, awsRegion, recipientAccountId, eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, a <major>.<minor> eventVersion, eventID/eventTime, userIdentity (type/accountId), a non-empty sourceIPAddress, requestParameters.cacheParameterGroupName and .cacheParameterGroupFamily, and responseElements {aRN, cacheParameterGroupName, cacheParameterGroupFamily, description, isGlobal} echoing the API result under lower-camel names, with no errorCode/errorMessage.
  Emulator: 'Error: Check timed out after 60.0s' with no traceback. The check's wire/trigger/far_end journal never gets past the trigger beat: it creates a cache parameter group (family 'redis7') under a fresh name up to five times, 45 s apart, and polls the rule's SQS target each time; no matching message ever arrives, so no envelope or record member is ever graded. The generated group names, account id, event ids and times are per-run values and are not part of the requirement.
  Why: anything that audits ElastiCache control-plane activity through CloudTrail→EventBridge — compliance rules, drift detectors, change-notification fan-out — sees no events at all against the emulator, so such a rule cannot be developed or tested locally; a client waiting on the event waits forever instead of receiving it.
  Fix: the CloudTrail→EventBridge management-event delivery path for ElastiCache — the recorded-call ingestion that must publish an 'AWS API Call via CloudTrail' event on the default bus with the CloudTrail record as its detail — together with the ElastiCache CreateCacheParameterGroup handler emitting its call record (requestParameters/responseElements).
  Related: open issue 20261229T132503Z-cloudtrail-elasticache-events-a-createcacheparametergroup-call-recorded-by.md describes this same missing delivery, but the replay report does NOT mark this check OWNED or ALREADY FILED, i.e. no open issue carries its current replay key, so the failure survives unclaimed and is filed here; if the platform matches it to that file, close this as its duplicate. Open issues 20261229T120216Z-cloudtrail-events-sns-a-createtopic-api-call-recorded.md, 20261229T164716Z-cloudtrail-events-logs-a-cloudwatch-logs-createloggroup-call.md and 20261229T164716Z-cloudtrail-events-memorydb-a-memorydb-createparametergroup-call-never.md report the same missing delivery for other services; none covers the ElastiCache path.
  Traces: cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 213/247 passed (86.2%); 26 mismatched, 8 errored, 0 skipped. Service cloudtrail__elasticache__events: 0/1 (0%), 1 failed.

Under the report heading `### cloudtrail__elasticache__events`:
  [mismatch] cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
    Error: Check timed out after 60.0s
(no OWNED / ALREADY FILED marker on this check)

The check wires an SQS queue as the single target of a default-bus rule whose pattern is {source:['aws.elasticache'], detail-type:['AWS API Call via CloudTrail'], detail:{eventSource:['elasticache.amazonaws.com'], eventName:['CreateCacheParameterGroup'], requestParameters:{cacheParameterGroupName:[{prefix:<this run's name prefix>}]}}}, grants events.amazonaws.com sqs:SendMessage on the queue for that rule ARN, then calls CreateCacheParameterGroup(CacheParameterGroupFamily='redis7') under a fresh name up to 5 times, 45 s apart, draining the queue between attempts.

Expected (AWS): one of those calls arrives on the queue as an 'AWS API Call via CloudTrail' event — envelope version '0', the caller's account and region, non-empty id, Z-suffixed time, resources []; detail.eventSource 'elasticache.amazonaws.com', detail.eventName 'CreateCacheParameterGroup', detail.awsRegion, detail.recipientAccountId, detail.eventType 'AwsApiCall', detail.eventCategory 'Management', detail.managementEvent true, detail.readOnly false, detail.eventVersion matching \d+\.\d+, detail.eventID/eventTime, detail.userIdentity.type/accountId, detail.sourceIPAddress non-empty, detail.requestParameters.cacheParameterGroupName/.cacheParameterGroupFamily, detail.responseElements == {aRN, cacheParameterGroupName, cacheParameterGroupFamily, description, isGlobal} echoing the CreateCacheParameterGroup result, and no errorCode/errorMessage.

Observed: nothing matching ever reaches the queue across all 5 triggers; the check is cut at its 60 s ceiling having never left the 'trigger' phase, so the emulator produced no event to compare at all.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).
1. Ensure the account has a CloudTrail trail recording management events.
2. Create an SQS standard queue and set its policy to allow Principal {Service: events.amazonaws.com} sqs:SendMessage on the queue ARN, conditioned on the rule ARN below.
3. PutRule on the default bus with EventPattern {source:['aws.elasticache'], detail-type:['AWS API Call via CloudTrail'], detail:{eventSource:['elasticache.amazonaws.com'], eventName:['CreateCacheParameterGroup']}}; PutTargets with the queue as the single target (expect FailedEntryCount 0).
4. Call elasticache:CreateCacheParameterGroup(CacheParameterGroupName=<new name>, CacheParameterGroupFamily='redis7', Description=<text>).
5. Poll ReceiveMessage on the queue for up to ~45 s per attempt, up to 5 attempts with a new group name each time.
6. OBSERVE: no message ever arrives and the check is cut at the 60 s ceiling. EXPECT one 'AWS API Call via CloudTrail' event whose envelope and detail carry the members listed under Evidence, including responseElements {aRN, cacheParameterGroupName, cacheParameterGroupFamily, description, isGlobal} and no errorCode/errorMessage.
7. Re-replay cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event to confirm the fix.
