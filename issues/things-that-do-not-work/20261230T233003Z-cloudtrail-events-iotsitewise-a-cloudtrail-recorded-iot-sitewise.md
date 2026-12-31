Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|return
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Commit: 000fdd7e5ec51f486183205ec50a306cea470bf8

# cloudtrail__events__iotsitewise: a CloudTrail-recorded IoT SiteWise CreateAssetModel is never published to the EventBridge default bus as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `000fdd7e5ec51f486183205ec50a306cea470bf8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssetModel

## Description
Cause 1 of 1: CloudTrail management events recorded for eventSource iotsitewise.amazonaws.com are never handed to the EventBridge default event bus, so a default-bus rule that matches them matches nothing and the entire CloudTrail->EventBridge delivery path for IoT SiteWise is dead. Failing check ids: cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

NOTE ON OVERLAP: the open issue 20261229T142931Z-cloudtrail-events-iotsitewise-an-iot-sitewise-createassetmodel-recorded.md describes the same delivery gap for this operation; the replay report did NOT mark this check as OWNED by it (its recorded replay key pins the failure to a `_drain` frame, while this run reports the bare runner timeout), so it is filed again here and that issue is named rather than treated as covering it. A fixer closing one should close both.

AWS: a successful write recorded by the account's trail is additionally published, best-effort, onto the default event bus of the caller's account and Region. The envelope carries source "aws.iotsitewise", detail-type "AWS API Call via CloudTrail", version "0", the caller's account id and region, a non-empty id, an RFC3339 time ending in 'Z', and resources []. Its `detail` is the CloudTrail record: eventSource "iotsitewise.amazonaws.com", eventName "CreateAssetModel", awsRegion and recipientAccountId of the caller, eventType "AwsApiCall", eventCategory "Management", managementEvent true, readOnly false, a dotted eventVersion, non-empty eventID and eventTime, a userIdentity whose type follows the caller's STS ARN resource kind (user->IAMUser, assumed-role->AssumedRole, root->Root) with the caller's accountId, a non-empty sourceIPAddress, requestParameters echoing the request (assetModelName, assetModelDescription) and responseElements echoing what the API returned. Smithy (com.amazonaws.iotsitewise#AWSIoTSiteWise): CreateAssetModel POST /asset-models, HTTP 202, output members assetModelId, assetModelArn, assetModelStatus all @required, so the record's responseElements are {assetModelId, assetModelArn, assetModelStatus:{state}} with state CREATING for a freshly created model. For the EventBridge leg the model says nothing: recorded behavior only - PutRule returns the rule ARN, PutTargets returns FailedEntryCount 0, and matching events then arrive on the SQS target. References cited by the check: iot-sitewise logging-using-cloudtrail, eventbridge eb-service-event-cloudtrail, awscloudtrail cloudtrail-event-reference-record-contents.

Emulator: the check stands up a standard SQS queue whose policy allows Principal {"Service":"events.amazonaws.com"} to sqs:SendMessage on the queue ARN under Condition ArnEquals aws:SourceArn = the rule ARN, puts a default-bus rule for {source:["aws.iotsitewise"], detail-type:["AWS API Call via CloudTrail"], detail:{eventSource:["iotsitewise.amazonaws.com"], eventName:["CreateAssetModel"], requestParameters:{assetModelName:[{prefix:<run prefix>}]}}} with that queue as its only target, then calls CreateAssetModel and drains the queue. The wiring phase succeeds (the rule ARN matches and FailedEntryCount is 0) and CreateAssetModel is served, but no message of any source or detail-type ever reaches the queue; the check is killed in phase 2/3 'trigger' by the runner's cap - "Check timed out after 60.0s". Nothing is refused: no non-2xx and no error code - the publication is simply absent.

Why: a client that reacts to 'AWS API Call via CloudTrail' events for IoT SiteWise - asset-model governance, audit-driven automation, tagging or compliance hooks keyed on eventName CreateAssetModel - never fires against the emulator, while the rule and target report healthy. The failure mode is a silent hang rather than an error, so a consumer waits out its own timeout instead of learning the integration is unavailable, and every downstream behavior gated on the event is untestable.

Fix: the CloudTrail recording-to-EventBridge fan-out (the component that turns a recorded management event into a default-bus publication) must emit the record for iotsitewise.amazonaws.com calls onto the default bus of the caller's account and Region with the envelope and `detail` above; the iotsitewise CreateAssetModel handler must contribute its requestParameters and the assetModelId/assetModelArn/assetModelStatus.state=CREATING responseElements to that record.

Traces: cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Expected: within seconds of a successful CreateAssetModel, one message on the rule's SQS queue whose body is an event with source "aws.iotsitewise", detail-type "AWS API Call via CloudTrail", version "0", the caller's account and region, resources [], and detail.eventSource "iotsitewise.amazonaws.com", detail.eventName "CreateAssetModel", detail.eventType "AwsApiCall", detail.eventCategory "Management", detail.managementEvent true, detail.readOnly false, detail.requestParameters.assetModelName = the model name submitted by the request, detail.responseElements = {assetModelId, assetModelArn, assetModelStatus:{state:"CREATING"}} equal to the values the CreateAssetModel response returned (those values come from the request/state, they are not fixed text).

Actual: the queue stays empty for the whole polling window (the check re-triggers under a new model name up to 5 times, 45 s per attempt) and receives no message of ANY source/detail-type. The runner stops the check at its budget with "Check timed out after 60.0s", verdict mismatch, stopped in phase 2/3 'trigger', so no envelope or detail assertion is ever reached. PutRule returns the expected rule ARN, PutTargets returns FailedEntryCount 0 and CreateAssetModel returns 202 with assetModelStatus.state "CREATING" - only the default-bus publication is missing.

## Steps to Reproduce
1. sqs.create_queue(QueueName=<q>); set its Policy to allow Principal {"Service":"events.amazonaws.com"}, Action sqs:SendMessage, Resource <queue arn>, Condition ArnEquals aws:SourceArn = arn:<partition>:events:<region>:<account>:rule/<r>.
2. events.put_rule(Name=<r>, EventPattern=json.dumps({"source":["aws.iotsitewise"],"detail-type":["AWS API Call via CloudTrail"],"detail":{"eventSource":["iotsitewise.amazonaws.com"],"eventName":["CreateAssetModel"],"requestParameters":{"assetModelName":[{"prefix":"<prefix>"}]}}})) on the default bus - observe the returned RuleArn equals arn:<partition>:events:<region>:<account>:rule/<r>.
3. events.put_targets(Rule=<r>, Targets=[{"Id":"queue","Arn":<queue arn>}]) - observe FailedEntryCount 0.
4. iotsitewise.create_asset_model(assetModelName="<prefix>-0", assetModelDescription="<desc>") - observe 202 with assetModelId/assetModelArn and assetModelStatus.state "CREATING".
5. Poll sqs.receive_message(QueueUrl=<q>, MaxNumberOfMessages=10, WaitTimeSeconds=1, MessageAttributeNames=["All"]) repeatedly for the polling window. Observe: no message ever arrives, instead of one 'AWS API Call via CloudTrail' event naming the asset model.
