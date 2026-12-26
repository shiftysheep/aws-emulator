Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
Issue-Key: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative|run#18|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: f758111bfb83c70845fab9a93f537c64bcee5c35

# lambda__s3__sqs: an enabled SQS event source mapping never delivers its message, so the disabled-mapping negative check cannot even calibrate

> _Note: this issue was identified against the code base at commit `f758111bfb83c70845fab9a93f537c64bcee5c35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
One cause.

Cause 1 of 1: an enabled SQS event source mapping does not deliver a queued message to its function, so the calibration leg the disabled-mapping negative differential is built on never completes.

AWS: an event source mapping created over an SQS queue with Enabled=true and BatchSize=1 polls that queue and invokes the function with the queued message within seconds of the SendMessage; the function's record of the delivery (here, a report object written to S3 under the configured prefix) appears promptly. That measured latency is what the check then uses to size the window in which a DISABLED mapping must deliver nothing, and to confirm that re-enabling it delivers the message queued while it was off. Recorded behavior only: AWS states no fixed latency, but the recording shows the enabled mapping delivering well inside the check's 90 s calibration budget.

Emulator: the check does not get past calibration — 'Check timed out after 60.0s'. One message sent to a queue behind an enabled, BatchSize=1 mapping produces no report at all inside the caller's wait, so neither the negative leg (a disabled mapping must deliver nothing) nor the re-enable leg (the message queued while disabled is delivered) is ever exercised.

Why: every consumer of an SQS event source mapping is affected — messages sit in the queue and the function is never invoked, so nothing built on SQS-triggered Lambda works, and the Enabled flag has no observable meaning because neither of its states delivers.

Fix: the SQS event-source-mapping poller in the Lambda service — the loop that reads the mapped queue and invokes the mapping's function (and honours Enabled/BatchSize). Related open issues 20261025T022656Z-lambda-s3-sqs-sqs-event-source-mappings-never.md and 20261029T072224Z-lambda-s3-sqs-an-sqs-event-source-mapping.md describe non-consuming SQS mappings and 20261126T113031Z-lambda-pipes-sqs-an-sqs-event-source-mapping--r2.md owns the same-named check under lambda__pipes__sqs; none of them carries this check's replay key.

Traces: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.

## Evidence
Check lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative:

    Error: Check timed out after 60.0s

The blocked step is the check's calibration leg, immediately after the mapping is created with enabled=True and batch_size=1:

    sqs.send_message(QueueUrl=queue["url"], MessageBody=calib_marker)
    calib_reports = _poll_reports(ctx, bucket, "reports/", lambda reports: bool(_matches(reports, calib_marker)), timeout_s=90)

Expected: the enabled mapping invokes the function with that one message and the function's report, containing a record whose body equals the sent marker, appears under the reports/ prefix. Actual: no such report appears, and the check is killed before it reaches the disabled leg or the re-enable leg.

## Steps to Reproduce
1. Clone the repo and replay lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.
2. Minimal repro: create an S3 bucket, an SQS queue, an execution role, and a function that writes one report object per invocation under reports/ listing the bodies of the records it received.
3. CreateEventSourceMapping(EventSourceArn=<queue ARN>, FunctionName=<fn>, BatchSize=1, Enabled=True).
4. SendMessage(QueueUrl=<queue URL>, MessageBody='<marker>') and list reports/ in the bucket: no report naming the marker ever appears, so the function was never invoked for that message.
