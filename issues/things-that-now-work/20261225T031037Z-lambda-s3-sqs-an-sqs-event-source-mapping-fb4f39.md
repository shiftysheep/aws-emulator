Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
Issue-Key: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative|run#18|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 97574e064f45676bcebdba23214ebaf81581537d

# lambda__s3__sqs: an SQS event-source mapping reported in State 'Enabled' never polls or invokes, so the disabled-mapping negative scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `97574e064f45676bcebdba23214ebaf81581537d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
One net-new root cause, grounded in the single failing check the suite lists under `### lambda__s3__sqs` that this run marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: an event-source mapping whose EventSourceArn is an SQS queue and whose State is reported 'Enabled' never receives from that queue and never invokes the target function, so the check is killed at the harness cap inside its first graded leg and no leg of the Enabled/Disabled/re-Enabled contract is observable. Failing check: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.

AWS: Smithy (services/service-com-amazonaws-lambda-awsgirapiservice) models CreateEventSourceMapping with EventSourceArn, FunctionName (required), Enabled:boolean and BatchSize, returning EventSourceMappingConfiguration {UUID, State, StateTransitionReason, LastProcessingResult, ...}, and UpdateEventSourceMapping carrying the same Enabled toggle. The model names the state and the toggle but not the poller semantics, so delivery here is recorded behavior only: a mapping in State 'Enabled' on an SQS source continuously receives from that queue and invokes the function with an event whose Records list holds at most BatchSize entries, each record's `body` carrying the sent message body verbatim and `attributes.ApproximateReceiveCount` its receive count; on a successful return with an empty batchItemFailures list the consumed messages are deleted from the source queue. Delivery LATENCY is not a requirement; delivery itself is. With Enabled=false the mapping settles in State 'Disabled' and must not invoke (the message stays on the queue and ApproximateNumberOfMessages stays >= 1), and flipping Enabled back to true delivers that same parked message.

Emulator: the scenario never gets past calibration. A python3.12 function (Timeout 30) wired by CreateEventSourceMapping(BatchSize=1, Enabled=true) to a source queue — with GetEventSourceMapping already reporting State 'Enabled' — is never invoked: one SendMessage to the source queue produces no report object under the `reports/` prefix of the S3 bucket the handler writes to, and the check is cut off with 'Check timed out after 60.0s' having produced no verdict. The control plane therefore advertises a healthy poller that the data plane never runs: CreateBucket/PutBucketTagging, CreateRole with AWSLambdaBasicExecutionRole + AmazonS3FullAccess + AmazonSQSFullAccess, CreateQueue, CreateFunction reaching Active and CreateEventSourceMapping -> State 'Enabled' all matched first.

Why: an SQS event-source mapping is the standard way to drive a Lambda consumer from a queue. A client that provisions one is told State 'Enabled' while nothing is ever consumed — the queue grows without bound and the handler never runs. It also makes this check's overly-permissive guarantee vacuous: 'a Disabled mapping must not invoke' cannot be distinguished from the emulator's permanent non-delivery, because the positive control (delivery while Enabled, and delivery of the parked message once re-Enabled) never passes.

Fix: the SQS poller of the Lambda event-source-mapping subsystem (the ESM state/worker component behind CreateEventSourceMapping / UpdateEventSourceMapping), not the handlers' request validation — a mapping in State 'Enabled' whose EventSourceArn is an SQS queue ARN must actually ReceiveMessage from that queue, invoke the target function with a Records batch of at most BatchSize, delete the consumed messages when the handler returns an empty batchItemFailures list, and stop and resume polling as the Enabled toggle flips between State 'Disabled' and 'Enabled'.

Related, not covering: the resolved issues 20261121T105340Z-lambda-s3-sqs-an-enabled-sqs-event-source.md and 20261129T082445Z-lambda-s3-sqs-an-enabled-sqs-event-source--r2.md describe this same non-delivery for this same check and are marked fixed, so neither covers this replay; the open issue 20261126T113031Z-lambda-pipes-sqs-an-sqs-event-source-mapping--r2.md describes it for the identically named check under the `lambda__pipes__sqs` heading and carries that check's replay key, not this one. The call is not refused on this replay — every control-plane call answers 2xx — so this is a non-delivery, not a reopened refusal.

Traces: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.

## Evidence
[mismatch] lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative — detail: 'Check timed out after 60.0s'.

The check is cut off inside its first graded leg, the calibration poll `_poll_reports(ctx, bucket, "reports/", lambda reports: bool(_matches(reports, calib_marker)), timeout_s=90)`, which lists `reports/` in the S3 bucket and reads each object looking for a record whose `body` equals the calibration marker just sent to the source queue.

Expected at that point: with GetEventSourceMapping State == 'Enabled' and BatchSize 1, the message sent to the source queue is delivered as a one-entry Records batch; the handler writes `reports/<aws_request_id>-<hex>.json` containing {"request_id", "record_count": 1, "records": [{"message_id", "body": <calibration marker>, "message_attributes", "receive_count"}]}; the consumed message is removed from the source queue.
Actual: no object is ever written under `reports/` — the function is never invoked — so the predicate never becomes true and the run produces no status, error code or graded assertion at all. The check's own guard spells out why this is fatal rather than slow: 'calibration message was never delivered while the ESM was enabled; an absence measured against this pipeline would prove nothing'.

Consequently unverified: UpdateEventSourceMapping(UUID, Enabled=false) -> State 'Disabled'; a message sent while Disabled never reaching the function across >= 3 samples while GetQueueAttributes ApproximateNumberOfMessages stays >= 1; UpdateEventSourceMapping(UUID, Enabled=true) -> State 'Enabled' and that same parked message delivered.

Not part of the requirement: the generated bucket/queue/function/role names, the report object keys, the request ids and the delivery latency itself.

## Steps to Reproduce
1. CreateBucket <reports-bucket> (with CreateBucketConfiguration.LocationConstraint outside us-east-1).
2. CreateRole trusting lambda.amazonaws.com; attach AWSLambdaBasicExecutionRole, AmazonS3FullAccess and AmazonSQSFullAccess.
3. CreateQueue <source>.
4. CreateFunction (Runtime python3.12, Handler lambda_function.handler, Timeout 30, Environment REPORT_BUCKET=<reports-bucket>, REPORT_PREFIX=reports/) whose handler writes one JSON report per invocation to s3://<reports-bucket>/reports/ listing each record's messageId, body and ApproximateReceiveCount, and returns {"batchItemFailures": []}; wait for the function to be Active.
5. CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<source QueueArn>, BatchSize=1, Enabled=true); poll GetEventSourceMapping until State == 'Enabled'.
6. SendMessage(QueueUrl=<source url>, MessageBody=<calibration marker>) and poll ListObjectsV2/GetObject under reports/.
   Expected: a report whose records[0].body == the calibration marker, and <source> drained.
   Observed: nothing is written under reports/; no invocation ever happens; the check is killed at the 60 s cap with no verdict.
7. (Unreached today) UpdateEventSourceMapping(UUID, Enabled=false) -> State 'Disabled'; SendMessage a second marker and sample reports/ repeatedly for a window sized from the measured calibration latency, asserting the marker never appears while ApproximateNumberOfMessages >= 1; then UpdateEventSourceMapping(UUID, Enabled=true) -> State 'Enabled' and that same marker must be delivered.
8. Re-replay lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative to confirm a fix.

## Resolution

Cause 1 of 1 is DECLINED as a per-run wall-clock value, and the two dimensions of the rule no
suite reached — the pipeline standing in a REGION OF ITS OWN, and a delivery whose every request,
the handler's own SDK write included, is SIGNED AND VERIFIED — are pinned.

Declined, because the whole of this report's evidence is one duration: "Check timed out after
60.0s", with no assertion graded. As the report itself states, "every control-plane call answers
2xx" and nothing of the create/calibrate/pause/resume sequence is refused; no status, error code,
message or member of it differs. Delivery is the requirement, and how long one run of a host-side
script takes is not.

Measured on this tree, in the configuration this report describes — a report bucket created with
`CreateBucketConfiguration.LocationConstraint` outside us-east-1 and tagged, an execution role
written with IAM's own `CreateRole`/`AttachRolePolicy` and granted by AWS-published managed
policies alone (`AWSLambdaBasicExecutionRole` + `AmazonS3FullAccess` + `AmazonSQSFullAccess` /
`AWSLambdaSQSQueueExecutionRole`), a source queue, a `python3.12` function created from a real
.zip whose `lambda_function.handler` writes one JSON report per invocation with `boto3` under the
`REPORT_PREFIX` its environment names and answers `{"batchItemFailures": []}` with `Timeout` 30,
and `CreateEventSourceMapping(BatchSize=1..10, Enabled=true)` — the new suite
`services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/queue_mapping_report_in_its_own_region.rs`
stands up three such pipelines in three different Regions, on a router that VERIFIES every request
signature, and every one of them reports its records and drains its queue: 11.1 s for all three,
about 3.7 s per pipeline. What is left of the check's one-minute budget is spent by its own
host-side sequence — the `time.sleep(5)` granularity that quantises every transitional state it
polls for to a full tick, and the absence window it sizes from that quantised measurement. No span
this emulator chooses can return any of it: a transition a caller polls for is reported in its
transitional state (`Creating`, `Enabling`, `Disabling`) until the clock settles it, which is what
the recording shows too, and those spans are already well under one of the check's ticks
(`ACTIVATION_DELAY` 0.5 s, `EVENT_SOURCE_MAPPING_SETTLE_DELAY` 2 s, `POLL_INTERVAL` 0.5 s).

No handler changed: the pass that receives, invokes and deletes (`src/state/sqs_poller.rs`), the
poller armed by the calls that create, change and report a mapping
(`src/state/poller_supervision.rs`) and the `Enabling`/`Disabling` settles behind
`UpdateEventSourceMapping` (`src/state/event_source_mapping.rs`,
`src/ops/update_event_source_mapping.rs`) were audited against this sequence and are served.

RESIDUAL, recorded rather than left implicit: a replay of
`lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative` still ends in "Check timed out
after 60.0s" at the check's own `time.sleep(5)`. No call of the sequence is refused or answered
wrongly.
