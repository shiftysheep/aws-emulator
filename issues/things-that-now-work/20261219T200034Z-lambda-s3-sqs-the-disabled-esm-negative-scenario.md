Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
Issue-Key: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative|run#18|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: a95d0c8548c840074eaa33bd4bd161e7c0849e29

# lambda__s3__sqs: the disabled-ESM negative scenario reaches no verdict — an ENABLED SQS event source mapping never invokes its function, so the run stalls to the 60 s cap at its calibration wait

> _Note: this issue was identified against the code base at commit `a95d0c8548c840074eaa33bd4bd161e7c0849e29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
1 net-new root cause, grounded in the one failing check under the `lambda__s3__sqs` heading that is neither ALREADY FILED nor OWNED (its three siblings — the dotnet/java/ruby S3-notification handler checks — are OWNED by 20261109T185037Z-lambda-s3-sqs-2-net-new-causes-s3-presigned-urls-are.md and are skipped).

Nearest open issues, none of which carries this check's replay key: 20261025T022656Z-lambda-s3-sqs-sqs-event-source-mappings-never.md (ESMs never consume, observed through BatchSize), 20261029T072224Z-lambda-s3-sqs-an-sqs-event-source-mapping.md (never invokes, observed around UpdateEventSourceMapping), and 20261126T113031Z-lambda-pipes-sqs-an-sqs-event-source-mapping--r2.md, which OWNS the identically named check under the `lambda__pipes__sqs` heading only. This check's own failure under `lambda__s3__sqs` is still live and un-gated, so it is filed here.

Cause 1 of 1: an SQS event source mapping that reports State=Enabled never delivers a queued message to its function, so the scenario's calibration wait never completes and the run hangs to the suite's 60 s cap with no verdict.
  AWS: Lambda polls the mapped queue as soon as create_event_source_mapping(EventSourceArn=<queue arn>, FunctionName=<fn>, BatchSize=1, Enabled=True) reaches State 'Enabled' (Smithy: lambda CreateEventSourceMapping / GetEventSourceMapping expose State and Enabled; the SQS poller is the mapping's whole purpose). A send_message on that queue is then handed to the function as an event whose Records[].body is the message body, normally within seconds, and the handler's side effect (here a report object written under `reports/` in S3) becomes visible. update_event_source_mapping(Enabled=False) stops the pollers and update_event_source_mapping(Enabled=True) resumes them, redelivering what was queued meanwhile. Recorded behavior only as to the exact stall point: the report carries no emulator response for any step.
  Emulator: nothing is answered — the replay reports only `Check timed out after 60.0s`, with no assertion reached. The first blocking wait in the scenario is the calibration leg: a message sent to the queue while the mapping is Enabled, polled for (bounded 90 s) until a report object naming that message body appears in S3. No report ever appears, so the mapping is not invoking the function; the run never reaches the disable/re-enable legs it exists to measure, and produces no verdict rather than a wrong one.
  Why: every SQS-triggered Lambda application is inert on this emulator. A client creates the mapping, sees State 'Enabled', sends a message and the function never runs — no error, no refusal, no dead-letter; the message simply sits in the queue. Nothing downstream of the handler (report objects, batch-item-failure handling, the Enabled=False/True contract) can be exercised at all.
  Fix: Lambda's SQS event-source poller — the component that, for a mapping in State 'Enabled', receives from the mapped queue, builds the Records batch (body, messageId, attributes.ApproximateReceiveCount, messageAttributes) and invokes the function, deleting successfully handled messages; plus its Enabled=False/True gating in UpdateEventSourceMapping so the stop-and-resume behaviour the negative leg measures exists once delivery works.
  Traces: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. lambda__s3__sqs: 4 failures; three are OWNED (dotnet/java/ruby S3-notification handler checks), this is the fourth.

[mismatch] lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
  Error: Check timed out after 60.0s

No assertion was reached, so the emulator recorded no status, no error code and no message. The scenario is: create a bucket, an execution role, a queue and a python3.12 function that writes a JSON report (request id, record count, each record's body/receive count) to `reports/` in the bucket; create_event_source_mapping(BatchSize=1, Enabled=True) and wait for State 'Enabled'; send a calibration message and poll S3 (bounded 90 s) until a report names it, measuring the pipeline's latency; then update_event_source_mapping(Enabled=False), idle 90 s, send a second message, hold its absence for max(3x latency, 15 s) while sampling S3 at least 3 times, assert ApproximateNumberOfMessages >= 1; then update_event_source_mapping(Enabled=True) and assert the still-queued message is delivered.

Expected (AWS): the calibration report appears within seconds of the send while the mapping is Enabled; after Enabled=False no report naming the second message appears and the message stays on the queue; after Enabled=True the second message is delivered.
Actual (emulator): the run never gets past the calibration wait — no report object is ever written, so nothing is answered and the whole check stalls to the harness's 60 s cap. The 60 s value is the harness cap and the bucket/queue/function names and markers are per-run values; the requirement is that an Enabled mapping invokes the function with the queued message.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative (report heading `lambda__s3__sqs`).
3. Isolate the calibration leg: create an SQS queue, a python3.12 function with an execution role carrying AWSLambdaBasicExecutionRole + AmazonSQSFullAccess, and lambda create_event_source_mapping(EventSourceArn=<queue arn>, FunctionName=<fn>, BatchSize=1, Enabled=True); poll get_event_source_mapping until State='Enabled'.
4. sqs send_message(QueueUrl=<url>, MessageBody='calib-1') and watch the function's side effect (an object written by the handler, or its log stream).
   Expected: the function is invoked within seconds with Records[0].body == 'calib-1' and the message is deleted from the queue.
   Actual: the function is never invoked and the message stays on the queue.
5. With delivery working, confirm the rest of the contract: update_event_source_mapping(Enabled=False) → State 'Disabled' and a newly sent message is NOT delivered and stays countable in ApproximateNumberOfMessages; update_event_source_mapping(Enabled=True) → State 'Enabled' and that same queued message is then delivered.

## Resolution

Cause 1 of 1 is DECLINED as a per-run wall-clock value, and the one dimension of the rule no suite
reached — WHICH INVOCATION each record of a batch belongs to, under an execution role granted by
attached published policies alone — is pinned.

Declined, because the whole of this report's evidence is one duration: "Check timed out after
60.0s", with no assertion graded and, as the report itself states, "no emulator response for any
step". No call of the create/calibrate/pause/resume sequence is refused, and no status, error code,
message or member of it differs; the report labels its non-delivery account an inference ("so the
mapping is not invoking the function") drawn from that one duration. Delivery is the requirement;
how long one run of a host-side script takes is not.

Measured on this tree, in the configuration the report describes (an S3 report bucket, an SQS
queue, an execution role written with IAM's own `CreateRole`/`AttachRolePolicy`, a `python3.12`
function created from a real .zip whose handler writes one report object per record with `boto3`,
and `CreateEventSourceMapping(BatchSize=1..10, Enabled=true)`): the new suite
`services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/queue_mapping_single_call_under_published_grants.rs`
stands up three such pipelines — three buckets, queues, roles, functions and mappings — sends their
messages, waits for every report object and for each queue to drain, in 12.6 s altogether. What is
left of the check's one-minute budget is spent by its own host-side sequence: a `time.sleep(5)`
granularity that quantises every transitional state it polls for to a full tick, and an absence
window it sizes from that quantised measurement. No span this emulator chooses can return any of it
— a transition a caller polls for is reported in its transitional state (`Creating`, `Enabling`,
`Disabling`) until the clock settles it, which is what the recording shows too.

No handler changed: the pass that receives, invokes and deletes (`src/state/sqs_poller.rs`), the
poller armed by the calls that create, change and report a mapping (`src/state/poller_supervision.rs`)
and the `Enabling`/`Disabling` settles behind `UpdateEventSourceMapping`
(`src/state/event_source_mapping.rs`, `src/ops/update_event_source_mapping.rs`) were audited against
this sequence and are served.

RESIDUAL, recorded rather than left implicit: a replay of
`lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative` still ends in "Check timed out
after 60.0s" at the check's own `time.sleep(5)`. No call of the sequence is refused or answered
wrongly.
