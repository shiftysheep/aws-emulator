Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
Issue-Key: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule|_drain#36|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 5b88b44b2868d33dbf5f9452f86e0a37b7c1bab8

# events__s3__sqs: the POST-Object vs PutObject reason-scoped EventBridge scenario still reaches no verdict — the run is cut off at the cap with neither the signed form upload answered nor an Object Created event delivered

> _Note: this issue was identified against the code base at commit `5b88b44b2868d33dbf5f9452f86e0a37b7c1bab8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostObject

## Description
1 net-new root cause, grounded in the one failing check under the `events__s3__sqs` heading that the replay report marks neither ALREADY FILED nor OWNED (its sibling, s3-multi-event-type-routing-sqs, is OWNED by 20261201T040345Z-events-s3-sqs-the-per-event-type-s3.md and is skipped).

Related but not covering: the open issue 20261209T040731Z-events-s3-sqs-the-post-object-vs-putobject--r3.md describes this same scenario, but it does not carry this check's replay key, so it does not cover this failure; this filing re-grounds it in the current replay.

Cause 1 of 1: the scenario produces no verdict — one of its blocking waits never completes, so the whole run hangs to the suite cap with no response, status or error recorded for any step.
  AWS: s3.PutBucketNotificationConfiguration(NotificationConfiguration={'EventBridgeConfiguration': {}}) makes the bucket publish `aws.s3` / detail-type 'Object Created' events to the default bus, and GetBucketNotificationConfiguration reports the EventBridgeConfiguration back. An EventBridge rule whose pattern pins detail.reason receives only the matching creations: a plain PutObject carries detail.reason 'PutObject', while a browser form upload carries detail.reason 'POST Object' (https://docs.aws.amazon.com/AmazonS3/latest/userguide/EventBridge.html), so the two rules are disjoint on the same bucket. A SigV4-signed POST Object to the bucket endpoint with a success_action_status=201 policy condition answers HTTP 201 — or a 307 whose body names a replacement <Endpoint> to retry against — and HeadObject then reports the uploaded ContentLength (https://docs.aws.amazon.com/AmazonS3/latest/API/API_PostObject.html). Each of these answers in ordinary API time; the per-reason event-routing semantics are recorded behavior only (the Smithy model expresses the notification configuration shape, not the reason literals).
  Emulator: nothing is answered at all — the replay records only `Check timed out after 60.0s`, with no assertion reached, no HTTP status and no error code. Two waits can hold it: the positive control (a plain PutObject's 'Object Created' event with detail.reason 'PutObject' reaching the PutObject-scoped rule's queue) and the signed multipart/form-data POST to the bucket URL, which the check sends with urllib and no client timeout, so an endpoint that accepts the connection and never responds hangs the run there. Hypothesis as to which of the two blocks: the report carries no emulator response for either.
  Why: a client gets neither an answer nor a refusal. A browser form upload — the only way a browser writes to S3 without credentials — either never completes or its creation event never arrives, and automation that tells a PutObject creation from a POST Object creation by detail.reason, the documented way to distinguish them, can never run. A hang is worse than a refusal: callers block to their own timeouts and have no error code to retry or branch on.
  Fix: whichever of the two seams holds the request open — S3's bucket-level POST Object route (the form-POST handler and its policy/signature verification, which must answer 201/303/307/4xx promptly) and the S3->EventBridge notification emitter, which must publish 'Object Created' with detail.reason set from the creating operation ('PutObject' for PutObject, 'POST Object' for a form upload) so that a reason-scoped rule matches exactly one of them. Neither may leave a request or a delivery outstanding.
  Traces: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. Per-service pass rate: events__s3__sqs 41/43 (95%), 2 failed; one is OWNED (s3-multi-event-type-routing-sqs), the other is this one.

[mismatch] events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
  Error: Check timed out after 60.0s

No assertion in the check was reached, so the emulator recorded no status, no error code and no message for any step. The scenario is: create a bucket; PutBucketNotificationConfiguration with an empty EventBridgeConfiguration and confirm GetBucketNotificationConfiguration reports it; create two SQS queues with policies allowing events.amazonaws.com sqs:SendMessage; create two rules on {"source":["aws.s3"],"detail-type":["Object Created"]} pinning detail.bucket.name to the bucket and detail.reason to 'PutObject' and 'POST Object' respectively, each targeting its own queue; PutObject and wait (bounded 180 s) for the PutObject-scoped queue to receive the event (the positive control, which also measures the S3->EventBridge->SQS latency); then send a SigV4-signed multipart/form-data POST Object to the bucket URL and assert HTTP 201 and the HeadObject ContentLength; then wait for the POST-scoped rule to receive the event with detail.reason 'POST Object' while the PutObject-scoped queue stays empty over a hold of 3x the measured latency; finally confirm a further PutObject still reaches the PutObject-scoped rule.

Expected (AWS): HTTP 201 from the form POST (or a 307 carrying <Endpoint>, which the check follows), HeadObject ContentLength equal to the posted payload length, one 'Object Created' event with detail.reason 'POST Object' on the POST-scoped queue and none on the PutObject-scoped one, and the PutObject-scoped rule still live afterwards — all within the bounded polls.
Actual (emulator): no response at all; the run hangs to the cap. The 60 s value is the harness's cap and the bucket, queue, rule and key names are per-run values; the requirement is that each call answers and each delivery arrives, carrying the reason literal of the operation that created the object.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-run events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule (report heading `events__s3__sqs`).
2. Isolate the first wait: create a bucket; s3.PutBucketNotificationConfiguration(Bucket=b, NotificationConfiguration={'EventBridgeConfiguration': {}}) and confirm GetBucketNotificationConfiguration reports EventBridgeConfiguration; create an SQS queue with a policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on its ARN; events.PutRule with EventPattern {"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":[b]},"reason":["PutObject"]}} and events.PutTargets to that queue; s3.PutObject; ReceiveMessage on the queue. Expected: one event with detail.reason='PutObject' within seconds — note whether it ever arrives.
3. Isolate the second wait: build a SigV4-signed POST policy form for the same bucket (conditions including {"success_action_status":"201"} and ["starts-with","$key",<prefix>]) and send a multipart/form-data POST with the fields in order key, ..., file to the bucket URL, WITH a client-side timeout set so the stall is observable rather than hanging. Expected: HTTP 201 (or 307 naming <Endpoint>), then head_object reporting the posted ContentLength.
4. With both legs answering, create the second queue and the 'POST Object'-scoped rule and confirm the form upload's event carries detail.reason='POST Object', is delivered only to that rule's queue, and that the PutObject-scoped queue stays empty (depth 0) while a subsequent PutObject still reaches it.

## Resolution

Neither seam this report names holds a request or a delivery open, and this time the whole
scenario was MEASURED rather than argued, beat for beat, on the emulator a customer starts — the
built binary, its own TLS port, request authentication on, with the form carrying no
`Authorization` header at all:

* twenty sequential signed S3 calls cost 126 ms in all (about 6 ms each), so no call of this
  scenario is slow and no connection is held;
* the bucket, the `EventBridgeConfiguration` written and read back, two reason-scoped rules with
  queue targets, a `PutObject`, the signed browser-form `POST` (HTTP 201 carrying the
  `PostResponse` document), the read-back of the posted bytes and all three `Object Created`
  deliveries answer, each hand-over arriving about 30 ms after the creation that produced it;
* `detail.reason` is the creating API's own literal — `PutObject` for the `PUT`, `POST Object`
  for the form upload — so each reason-scoped rule receives its own path's creations and none of
  the other's, and the withheld path is still live for a later `PUT`.

What the replayed check diverges on is its own wall clock, as the earlier reports of this replay
key also found. Its `_drain` receives with `WaitTimeSeconds=5` and ends only on a poll that comes
back EMPTY, and "if no messages are available and the wait time expires, the call does not return
a message list" (`ReceiveMessageRequest$WaitTimeSeconds`) — so every beat of the scenario costs at
least one whole five-second wait, the latency it measures that way is therefore just over five
seconds, and the quiet hold it computes from it (three times that) costs four more such waits.
Reconstructed beat for beat against this checkout, the scenario takes 40.4 s on the started binary
and 40.6 s in process, of which under 0.5 s is the emulator's; the check's own shape is longer
still, against the harness's 60 s cap. Nothing the emulator answers shortens those windows: a long
poll here returns as soon as an arrival is signalled and otherwise exactly at the wait it was
asked for.

Two explanations this report offers were tested and ruled out rather than assumed: a queue policy
carrying NO `Condition` at all — the policy this report's own steps describe — admits the
deliveries exactly as the scoped one does, and a creation made while a consumer is PARKED in a
long poll ends that poll with its envelope instead of leaving it for the consumer's next look.
The second of those was the one seam no suite covered, because every existing suite receives
AFTER the creation; it is covered now by
`services/service-com-amazonaws-s3-amazons3/tests/all/object_event_awaited_by_a_long_poll.rs`,
which starts the poll first and makes each of the two creations while it waits.
