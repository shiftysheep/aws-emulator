Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
Issue-Key: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule|_drain#36|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: deeb0857dcc345907db5cf43876809bec3dd7baa

# events__s3__sqs: the S3 → EventBridge → SQS delivery path for a form POST upload never settles, so the POST-Object/PutObject reason scoping is never graded

> _Note: this issue was identified against the code base at commit `deeb0857dcc345907db5cf43876809bec3dd7baa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostObject

## Description
Cause 1 of 1: the check that grades S3 EventBridge "Object Created" reason scoping across a browser form-POST upload and a PutObject upload is killed at its 60 s budget before it reaches a verdict — the two rule-scoped deliveries into the two SQS queues do not settle in the time AWS settles them in. Failing check id: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.

AWS: recorded behavior only for the wall-clock. For the behavior itself, AWS documents that a bucket with an EventBridgeConfiguration emits an `aws.s3` / `Object Created` event whose detail.reason names the API that created the object — `POST Object` for a browser form-POST upload and `PutObject` for a PutObject — so an EventBridge rule whose pattern pins detail.reason to one of them receives only that one. In the recording the bucket's notification configuration reads back with EventBridgeConfiguration, PutTargets reports FailedEntryCount 0, the form POST is accepted (after following any 307 naming a replacement <Endpoint>), the POST-scoped queue receives the event and the PutObject-scoped queue receives nothing, all inside the check's budget.

Emulator: the check times out after 60.0 s with no assertion reached, so neither the positive leg (the POST-scoped rule receiving the event) nor the negative leg (the PutObject-scoped rule receiving nothing) is observed. The sibling check in this same service heading, events__s3__sqs.s3-multi-event-type-routing-sqs, fails on per-event-type S3 → EventBridge routing and is OWNED by 20261201T040345Z-events-s3-sqs-the-per-event-type-s3.md; that issue does not carry this check's replay key, so this failure is filed here and named against it rather than left unreported.

Why: a client that enables EventBridge notifications on a bucket and scopes a rule by detail.reason gets neither the event it subscribed to nor the confinement it relied on within any usable latency. An application that fans S3 object-creation out to SQS through EventBridge therefore appears dead, and a negative guarantee ("a form POST must not trigger the PutObject-scoped consumer") cannot be relied on because nothing is delivered either way.

Fix: the S3 → EventBridge emission path for object-creation events (the PutObject/PostObject handlers' notification side effect and the bucket's EventBridgeConfiguration state) together with EventBridge rule matching and target delivery to SQS — the event must be emitted with the creating API in detail.reason and routed to matching targets promptly, not left unsettled.

Traces: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.

## Evidence
Check events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule, verdict mismatch:

  Error: Check timed out after 60.0s

Expected (AWS): after PutBucketNotificationConfiguration sets EventBridgeConfiguration and two rules are created — one pinned to detail.reason == "POST Object" and one to detail.reason == "PutObject", each targeting its own queue with FailedEntryCount 0 — a browser form-POST upload delivers exactly one `aws.s3`/`Object Created` event to the POST-scoped queue and nothing to the PutObject-scoped queue, while a PutObject does the reverse; as in the recording, within the check's budget.
Actual (emulator): the check is killed at 60.0 s without reaching either leg, so no delivery (and no confinement) is observable at all.

## Steps to Reproduce
1. Create a bucket and call PutBucketNotificationConfiguration with NotificationConfiguration={"EventBridgeConfiguration": {}}; confirm GetBucketNotificationConfiguration reports EventBridgeConfiguration.
2. Create two SQS queues and two EventBridge rules on the default bus with patterns {source: ["aws.s3"], detail-type: ["Object Created"], detail: {bucket: {name: [<bucket>]}, reason: ["POST Object"]}} and the same with reason ["PutObject"]; PutTargets each rule at its queue.
3. Upload an object with a browser-style form POST to the bucket endpoint (following a 307 that names a replacement <Endpoint>).
4. Poll both queues.
5. Observe no event arrives at the POST-scoped queue within any usable window and the check's process is killed at its budget.
6. Equivalently: replay behavioral check events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.
