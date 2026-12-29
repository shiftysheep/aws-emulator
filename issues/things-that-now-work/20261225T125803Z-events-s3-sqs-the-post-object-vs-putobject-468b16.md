Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
Issue-Key: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule|_drain#36|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: bd3f9276004c893bcd466b40fb97e22b41ad0def

# events__s3__sqs: the POST-Object vs PutObject reason-scoped EventBridge scenario still reaches no verdict — the run stalls past the 60s cap

> _Note: this issue was identified against the code base at commit `bd3f9276004c893bcd466b40fb97e22b41ad0def`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostObject

## Description
Cause 1 of 1: the S3 → EventBridge → SQS delivery path never advances far enough for the reason-scoped routing to be graded; the check is cut off at the harness cap. Failing check: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.

AWS: recorded behavior only (the S3/EventBridge integration is documented, not modelled as a Smithy operation — https://docs.aws.amazon.com/AmazonS3/latest/userguide/EventBridge.html and API_PostObject). On a bucket whose notification configuration carries an EventBridgeConfiguration, every object creation publishes an `aws.s3` / `Object Created` event to the default bus whose detail.reason names the API that created the object — `PutObject` for a signed PUT and `POST Object` for a browser form POST. Two rules on the same bucket that differ only in detail.reason therefore each receive exactly their own uploads, and an SQS target with an events.amazonaws.com SendMessage policy receives the matching event.

Emulator: the replay never gets a verdict. The suite reports `[mismatch] ... Error: Check timed out after 60.0s`. The check's first beat — PutObject to the bucket, then _poll_until over ReceiveMessage on the PutObject-scoped queue for the event naming that key — is the positive control, and it does not complete inside the cap, so neither the positive delivery nor the negative (the PutObject-scoped rule receiving nothing for a form-POST upload) is ever observed.

Why: a client that enables EventBridge notifications on a bucket and routes on detail.reason gets no delivery it can wait on, and cannot distinguish a PutObject-created object from a POST-Object-created one. Rules scoped by reason silently match nothing, so event-driven pipelines keyed on the creating API never fire.

Fix: the S3 notification publisher for EventBridge-configured buckets and its hand-off to the EventBridge rule matcher/SQS target delivery — the component that emits the `aws.s3` / `Object Created` event with detail.reason set from the creating API and delivers matches to the rule's SQS target.

The already-open 20261209T040731Z-events-s3-sqs-the-post-object-vs-putobject--r3.md describes the same scenario stalling but does not carry this check's replay key, so this failure is still ungated; 20261201T040345Z-events-s3-sqs-the-per-event-type-s3.md covers a different check.

Traces: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.

## Evidence
Expected: after PutBucketNotificationConfiguration with EventBridgeConfiguration and two rules — one with detail {bucket.name: [<bucket>], reason: ["PutObject"]}, one with reason: ["POST Object"] — each targeting its own SQS queue, a signed PutObject of nd-post/via-put-<suffix>.bin makes the PutObject-scoped queue receive an aws.s3 / Object Created message whose detail.object.key is that key, and a browser form POST of another key makes only the POST-Object-scoped queue receive a message while the PutObject-scoped queue stays empty.

Actual: `[mismatch] events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule — Error: Check timed out after 60.0s`. The positive control (_poll_until over _drain on the PutObject-scoped queue for the PutObject key, timeout_s=180) never satisfies its predicate before the harness cap, so no assertion on either queue is reached.

## Steps to Reproduce
1. CreateBucket, then PutBucketNotificationConfiguration with NotificationConfiguration={'EventBridgeConfiguration': {}} and confirm GetBucketNotificationConfiguration reports it.
2. CreateQueue twice and SetQueueAttributes on each with a Policy allowing events.amazonaws.com sqs:SendMessage from arn:*:events:<region>:<account>:rule/*.
3. PutRule twice with EventPattern {source:["aws.s3"], detail-type:["Object Created"], detail:{bucket:{name:[<bucket>]}, reason:["PutObject"]}} and the same with reason ["POST Object"], and PutTargets each rule onto its queue.
4. PutObject to nd-post/via-put-<suffix>.bin and poll ReceiveMessage on the PutObject-scoped queue for a message whose detail.object.key is that key. Nothing arrives; the check is cut off at the 60s cap.

## Resolution

The delivery path this report names does advance, and it advances in milliseconds. Driven
beat for beat against this checkout, a bucket carrying the `EventBridgeConfiguration` alone —
written and read back — with two reason-scoped rules on the default bus, each targeting its
own queue whose policy admits the EventBridge service principal, hands every creation to the
rule pinning the API that made it: `PutObject` for a signed `PUT`, `POST Object` for a signed
browser-form `POST`, with the posted object readable afterwards and the other rule's queue
holding, hiding and delaying nothing. Five creation runs of up to four creations each cost
0.31 s in all (the suite added here), and the three regional rows of the existing
`object_event_reason_routing_across_regions` suite cost 0.20 s.

What the replayed check diverges on is its own wall clock, as the earlier reports of this
replay key also found. Its `_drain` helper receives with `WaitTimeSeconds=5` and ends only on
a receive that hands nothing over, and "if no messages are available and the wait time
expires, the call does not return a message list" (`ReceiveMessageRequest$WaitTimeSeconds`):
about ten of its receives are empty by construction — the queue each positive beat drains
after its envelope, plus the negative windows, which are empty against AWS too — so roughly
fifty seconds of the run is waiting Amazon SQS is obliged to honour, beside the check's own
`max(3L, 15 s)` quiet hold, against the replay harness's 60 s cap (the check's own declared
budget is 900 s). Nothing the emulator answers shortens those windows: a poll with something
to hand over returns at once, and a poll with nothing returns exactly at the wait it asked
for — answering it sooner would be the defect.

What this commit adds is the coverage for the axis no suite pinned: a RUN of creations
rather than one of each. `object_event_reason_split_over_a_creation_run.rs` drives five runs
differing in how many creations they make and in which order they interleave the two creation
paths — including a run of form uploads alone and one that writes the same key twice — and
takes each queue the way the replayed check takes it, receiving up to ten messages and
deleting each by its receipt handle until a receive hands nothing over, so what is asserted
is the set of keys a consumer really took off each queue, that no envelope was published
twice or leaked to the rule pinning the other reason, and that each drained queue reports no
depth at all.
