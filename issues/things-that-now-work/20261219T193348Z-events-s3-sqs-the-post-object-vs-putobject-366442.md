Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
Issue-Key: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule|_drain#36|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 7e53020b9619d1bcebb32e49da3411a40c8bdcec

# events__s3__sqs: the POST-Object vs PutObject reason-scoped EventBridge scenario still reaches no verdict — a signed POST Object upload or the S3→EventBridge 'Object Created' delivery never answers, hanging the run to the harness cap

> _Note: this issue was identified against the code base at commit `7e53020b9619d1bcebb32e49da3411a40c8bdcec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostObject

## Description
One net-new root cause under the service heading `events__s3__sqs`. It is the only failing check under this heading that the replay report marks neither ALREADY FILED nor OWNED (the sibling s3-multi-event-type-routing-sqs is OWNED by 20261201T040345Z-events-s3-sqs-the-per-event-type-s3.md and is skipped).

Nearest open issue: 20261209T040731Z-events-s3-sqs-the-post-object-vs-putobject--r3.md describes the same scenario stalling. It does NOT carry this check's replay key (the suite did not mark this check OWNED by it), so it does not gate a fix against this check and is named here rather than relied on.

Cause 1 of 1: the POST-Object/PutObject reason-scoped EventBridge scenario produces no verdict at all — one of its blocking waits never completes and the run is cut off at the suite cap with no status, no error code and no delivery recorded. Failing check: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.

AWS: Smithy models the enabling call — S3 PutBucketNotificationConfiguration (PUT /{Bucket}?notification, httpPayload NotificationConfiguration, required Bucket + NotificationConfiguration) with NotificationConfiguration.EventBridgeConfiguration (an empty structure, doc: "Enables delivery of events to Amazon EventBridge"), and GetBucketNotificationConfiguration must then report that member back. The delivery semantics themselves are recorded behavior only (AWS documents them at AmazonS3/latest/userguide/EventBridge.html and API_PostObject.html): once EventBridgeConfiguration is set, every object creation on the bucket publishes one `aws.s3` / detail-type "Object Created" event to the default bus, whose `detail.reason` names the creating operation — the fixed literal "PutObject" for a PutObject and the fixed literal "POST Object" for a browser form upload — so an EventBridge rule whose pattern pins `detail.reason` receives only the matching creations. POST Object itself is not in the Smithy model (it is a browser form route, not an SDK operation): a SigV4 POST-policy multipart/form-data submission to the bucket URL with success_action_status=201 answers HTTP 201 promptly (or a 307 whose body names a replacement <Endpoint>, which a client follows), and HeadObject then reports the posted ContentLength. Every step answers in ordinary API time; the check's own polls are bounded at 180 s each.

Emulator: nothing is answered. The replay records only `Error: Check timed out after 60.0s` — no assertion in the check is reached, so no HTTP status, no error code and no message exists for any step. Two seams can hold it: (a) the positive control, a plain PutObject whose "Object Created"/reason "PutObject" event must reach the PutObject-scoped rule's queue, and (b) the signed multipart/form-data POST to the bucket URL, which the check sends with urllib and no per-request deadline, so an endpoint that accepts the connection and never responds hangs there. Which of the two blocks is Hypothesis: the report carries no response from the emulator to distinguish them. The 60 s value is the harness cap and the bucket/queue/rule names are per-run values; the requirement is that each call answers and each delivery arrives.

Why: a client gets neither an answer nor a refusal. Browser-based form upload is the only way a browser writes to S3 without credentials, and against this emulator it either never completes or its creation event never arrives; automation that tells a PutObject creation apart from a POST Object creation by `detail.reason` — the documented way to distinguish them — can never run. A hang is worse than a refusal: SDK and HTTP callers block to their own timeouts and have no code to retry on.

Fix: whichever of the two seams holds the request open — S3's bucket-level POST Object route (its POST-policy/signature verification and response path, which must answer 201 or 303 on success and a 4xx on refusal, promptly), and the S3→EventBridge notification emitter that must publish one "Object Created" event per creation with `detail.reason` set from the creating operation ("PutObject" vs "POST Object") and `detail.bucket.name` set to the bucket. Neither may leave a request or a delivery outstanding. Not in scope: the EventBridge→SQS target leg, which other checks under this heading exercise successfully (events__s3__sqs 41/43 passing).

Traces: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. Per-service pass rate: events__s3__sqs 41/43 (95%), 2 failed — one OWNED (s3-multi-event-type-routing-sqs), this one unowned.

[mismatch] events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
  Error: Check timed out after 60.0s

The check's sequence, in order: create a bucket; PutBucketNotificationConfiguration(NotificationConfiguration={'EventBridgeConfiguration': {}}) and assert GetBucketNotificationConfiguration reports EventBridgeConfiguration back; create two SQS queues with policies allowing events.amazonaws.com:sqs:SendMessage; create two rules on {"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":[<bucket>]},"reason":[<reason>]}}, one pinning reason "PutObject" and one "POST Object"; PutObject and wait (bounded 180 s) for the PutObject-scoped queue; then send a SigV4-signed multipart/form-data POST Object (success_action_status=201) to the bucket URL and assert HTTP 201 + HeadObject ContentLength; then wait for the POST-scoped rule to receive the event with detail.reason "POST Object" while the PutObject-scoped queue stays empty.

Expected (AWS): HTTP 201 from the form POST (or a 307 carrying <Endpoint>, which the check follows); HeadObject ContentLength equal to the posted payload length; exactly one "Object Created" event with detail.reason == "POST Object" on the POST-scoped queue and none on the PutObject-scoped queue; the PutObject-scoped queue still live for a later PutObject. The reason strings are fixed text; the bucket name, object keys and queue names are values taken from the request.

Actual (emulator): no response, no status and no event at all — the run is terminated at the 60 s harness cap with none of the above observed.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule (report heading `events__s3__sqs`).
3. Isolate the first wait: create a bucket B; s3 put_bucket_notification_configuration(Bucket=B, NotificationConfiguration={'EventBridgeConfiguration': {}}); confirm get_bucket_notification_configuration(Bucket=B) reports EventBridgeConfiguration. Create an SQS queue with a policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on its ARN; events put_rule with EventPattern {"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":[B]},"reason":["PutObject"]}} and put_targets to that queue; s3 put_object(Bucket=B, Key="nd-post/via-put.bin", Body=b"x"*1024); receive_message on the queue. Expected: one event with detail.reason == "PutObject" within seconds. Record whether it ever arrives.
4. Isolate the second wait: build a SigV4 POST-policy form for B (conditions: bucket, starts-with $key, x-amz-algorithm, x-amz-credential, x-amz-date, success_action_status=201, content-length-range) and send a multipart/form-data POST with the fields in order (policy fields, key, then file) to the bucket URL, WITH a short client-side timeout so the stall is observable rather than hanging. Expected: HTTP 201 (or a 307 naming <Endpoint>), then head_object(Bucket=B, Key=<posted key>) reporting the posted ContentLength.
5. With both legs answering, confirm the form upload's event carries detail.reason == "POST Object", names detail.bucket.name == B, reaches only the POST-Object-scoped rule's queue, and that a subsequent plain put_object still reaches the PutObject-scoped queue.

## Resolution

Neither seam this report names holds a request or a delivery open, and the replayed check's own
traceback says so: its divergence is recorded inside `_drain`'s `ReceiveMessage`, so the run had
already got past the form `POST` the report hypothesises about.

Both legs were driven end to end against this checkout, on the emulator a customer STARTS — the
built binary, its own port, request authentication on, reached over TLS, with the form carrying no
`Authorization` header at all. The bucket, the `EventBridgeConfiguration` written and read back,
two reason-scoped rules with queue targets, a `PutObject`, a signed browser-form `POST`, the
read-back of the posted bytes and both deliveries all answer, and the whole six-leg suite holding
it finishes in 22.7 s
(`core/router/tests/all/s3_form_post_reason_rules_on_a_started_emulator`, run from
`cfn_deployed_pipeline_on_a_started_emulator`). In process the same scenario completes in 0.5 s
(`core/router/tests/all/s3_form_post_upload_routes_by_event_bridge_reason`).

What the replayed check diverges on is its OWN wall clock. Its `_drain` helper polls with
`WaitTimeSeconds=5`, and the polls that are empty by construction — the queue each positive beat
drains after its envelope, plus the two negative windows — each cost exactly that wait, because
"if no messages are available and the wait time expires, the call does not return a message list"
(`ReceiveMessageRequest$WaitTimeSeconds`). Measured here, an empty long poll costs the 5 s it was
asked for and not a millisecond more, and a poll with something to hand over returns at once: the
in-process scenario costs 10.5 s with `WaitTimeSeconds=5` on its two negative drains and 0.5 s
without them. Beside the check's own `max(3L, 15 s)` quiet hold, that is more than the replay
harness's 60 s cap, while the check's own declared budget is 900 s. Nothing the emulator answers
shortens those windows.

What this commit adds is the coverage that was missing: the form upload and its reason-scoped
routing on the STARTED binary — where the `POST` carries no `Authorization` header, every other
call's credentials are verified, each call arrives over its own TLS connection and the deliveries
are made on that process's own multi-thread runtime — including the two observables no suite
pinned, which the check asserts: what the withheld queue REPORTS it holds
(`ApproximateNumberOfMessages`) once the form upload's envelope has been delivered, and that the
withheld path is still live for a later `PutObject`.
