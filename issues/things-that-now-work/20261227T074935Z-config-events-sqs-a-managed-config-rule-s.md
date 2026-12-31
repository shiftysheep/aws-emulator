Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__events__sqs.config-compliance-change-event-reaches-eventbridge-with-old-and-new-verdicts
Issue-Key: config__events__sqs.config-compliance-change-event-reaches-eventbridge-with-old-and-new-verdicts|_drain_events#12|TimeoutError|raise TimeoutError(f"{description}: the run budget ended first; not graded")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 2bd5833a4ee66a507aea42d100d7c28c2e5a80cc

# config__events__sqs: a managed Config rule's compliance verdict never reaches EventBridge — no 'Config Rules Compliance Change' event is ever published for an evaluated resource

> _Note: this issue was identified against the code base at commit `2bd5833a4ee66a507aea42d100d7c28c2e5a80cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule

## Description
Cause 1 of 1: after a configuration recorder is started and the managed rule S3_BUCKET_VERSIONING_ENABLED is put with a scope naming one AWS::S3::Bucket whose versioning is off, no `Config Rules Compliance Change` event ever reaches an EventBridge rule's SQS target — the check drains the queue for its whole budget (first-event budget 540 s) and sees nothing for that rule, so the NON_COMPLIANT verdict, and the later COMPLIANT verdict with oldEvaluationResult NON_COMPLIANT after versioning is enabled, are both unobservable.

  AWS: recorded behavior (the Config/EventBridge event body is documented, not modelled in Smithy): once a recorder is recording and a rule is created, AWS Config evaluates the in-scope resource and publishes to the default event bus an event with source `aws.config`, detail-type `Config Rules Compliance Change`, the caller's account and the request's region, and a detail carrying messageType `ComplianceChangeNotification`, resourceType `AWS::S3::Bucket`, resourceId = the evaluated bucket, and newEvaluationResult.complianceType = NON_COMPLIANT for a bucket with versioning off (with newEvaluationResult.evaluationResultIdentifier.evaluationResultQualifier.configRuleName naming the rule). When the resource is changed so the rule passes, a second such event carries newEvaluationResult.complianceType COMPLIANT and oldEvaluationResult.complianceType NON_COMPLIANT. Reference: the Config Rules Compliance Change event in the EventBridge event reference.
  Emulator: nothing with that source/detail-type for that rule is delivered. The check's drain ends with `TimeoutError: a Config Rules Compliance Change event for rule 'sim2real-behav-cfg-rule-<id>' reporting NON_COMPLIANT for bucket 'sim2real-behav-cfg-evt-<id>': the run budget ended first; not graded` — i.e. the first verdict never arrived, so the whole old-verdict/new-verdict leg is unreachable. The EventBridge rule and its SQS target are created by the same harness helper that other passing checks in this replay use, so the missing piece is on the Config side: either the managed rule is never evaluated against the in-scope resource, or its evaluation result is stored without publishing the compliance-change notification to the default bus.
  Why: compliance-change events are the standard way to drive remediation (a rule → EventBridge → Lambda/SSM Automation/queue chain). With none published, a client's entire compliance automation is silent: no remediation fires, no alert is raised, and polling GetComplianceDetailsByConfigRule is the only remaining option — which is exactly what the event exists to avoid.
  Fix: the config service's managed-rule evaluation path (evaluating S3_BUCKET_VERSIONING_ENABLED against the scoped AWS::S3::Bucket when the rule is put and again when the resource changes) and the step that publishes each verdict transition onto the default event bus as source aws.config / detail-type 'Config Rules Compliance Change' with the ComplianceChangeNotification detail (messageType, resourceType, resourceId, newEvaluationResult and, on a transition, oldEvaluationResult). Related but distinct open issues: 20261224T102631Z-config-lambda-config-lambda-iam-s3-bring-up.md and 20261224T102734Z-config-lambda-the-config-recorder-custom-rule-setup.md (custom-rule setup consuming the budget) and 20261225T003443Z-config-sqs-the-unrecorded-vs-recorded-read-path--r3.md (read path); none covers the managed-rule compliance-change event.
  Traces: config__events__sqs.config-compliance-change-event-reaches-eventbridge-with-old-and-new-verdicts.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), check config__events__sqs.config-compliance-change-event-reaches-eventbridge-with-old-and-new-verdicts, verdict error:

TimeoutError: a Config Rules Compliance Change event for rule 'sim2real-behav-cfg-rule-3618254e2a24' reporting NON_COMPLIANT for bucket 'sim2real-behav-cfg-evt-f418e4dbb556': the run budget ended first; not graded (raised from `_drain_events`, first-event budget 540 s)

Setup, from the check: an EventBridge rule with pattern {"source": ["aws.config"], "detail-type": ["Config Rules Compliance Change"]} targeting an SQS queue; the recorder started; a bucket created and asserted to have versioning OFF; PutConfigRule for managed SourceIdentifier S3_BUCKET_VERSIONING_ENABLED scoped to {ComplianceResourceTypes: ["AWS::S3::Bucket"], ComplianceResourceId: <bucket>}.

Expected: an envelope with source 'aws.config', detail-type 'Config Rules Compliance Change', the caller's account and the request's region, detail.messageType 'ComplianceChangeNotification', detail.resourceType 'AWS::S3::Bucket', detail.resourceId == the bucket, detail.newEvaluationResult.complianceType 'NON_COMPLIANT' and newEvaluationResult...configRuleName == the rule; then, after PutBucketVersioning Enabled, a second envelope with newEvaluationResult.complianceType 'COMPLIANT' and oldEvaluationResult.complianceType 'NON_COMPLIANT'.

Actual: no event matching that rule name arrives for the duration of the budget. Rule and bucket names above are per-run values.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; use a client in the suite's default region.
2. PutRule on the default bus with EventPattern {"source": ["aws.config"], "detail-type": ["Config Rules Compliance Change"]} and PutTargets an SQS queue (with a queue policy allowing events.amazonaws.com from that rule ARN).
3. Put a configuration recorder + delivery channel and StartConfigurationRecorder.
4. CreateBucket (versioning off) and confirm GetBucketVersioning reports no Status.
5. PutConfigRule with Source {Owner: AWS, SourceIdentifier: S3_BUCKET_VERSIONING_ENABLED} and Scope {ComplianceResourceTypes: [AWS::S3::Bucket], ComplianceResourceId: <bucket>}.
6. ReceiveMessage from the queue: no envelope with source aws.config / detail-type 'Config Rules Compliance Change' naming that rule and bucket ever arrives.
7. PutBucketVersioning Status=Enabled and drain again: no COMPLIANT-with-oldEvaluationResult event arrives either.
