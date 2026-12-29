Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
Issue-Key: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative|run#18|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: c7c0273c26741edb7d81fad348646cfb28cb8978

# lambda__s3__sqs: the disabled-SQS-event-source-mapping negative scenario never settles — the mapping's own measured delivery latency is never established, so neither the no-delivery window nor the re-enable catch-up is reachable

> _Note: this issue was identified against the code base at commit `c7c0273c26741edb7d81fad348646cfb28cb8978`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Cause 1 of 1 — the SQS event-source-mapping disabled/re-enabled negative scenario reaches no verdict (check: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative).
AWS: recorded behavior only (Smithy models CreateEventSourceMapping/UpdateEventSourceMapping with Enabled and the EventSourceMappingConfiguration.State lifecycle, but states nothing about delivery timing). The recording shows: an ENABLED SQS event-source-mapping delivers a queued message and the function writes its report object to the S3 report bucket, which establishes the mapping's own measured delivery latency; the mapping is then DISABLED and, for a window sized from that measured latency, a message queued while it is disabled is NOT delivered (no new report object appears and the message stays in the queue); re-enabling the mapping then delivers exactly that message that was queued while it was disabled.
Emulator: the check is killed by the harness after 60 s with no verdict — 'Error: Check timed out after 60.0s'. The scenario cannot get past its first, positive leg: the enabled mapping's baseline delivery (the one that sizes the no-delivery window) never completes, so the disabled-window observation and the re-enable catch-up are never reached. Hypothesis: the SQS event-source-mapping poller never delivers the baseline message to the function, or the function's S3 report write never lands, so the check's wait for the first report object never resolves.
Why: a client that disables an event-source-mapping to stop consumption, and re-enables it expecting the backlog queued meanwhile to be drained, has no guarantee at all here — neither the suppression nor the catch-up is observable, and the enabled mapping's basic delivery is not demonstrated either.
Fix: the SQS event-source-mapping poller and its Enabled/State handling in the lambda event-source-mapping component (baseline delivery, suppression while disabled, and delivery of messages queued during the disabled window on re-enable). Open issue 20261126T113031Z-lambda-pipes-sqs-an-sqs-event-source-mapping--r2.md carries the identically-named check under the lambda__pipes__sqs heading, and 20261208T132500Z-events-lambda-sqs-an-sqs-event-source-mapping--r5.md covers the delete-mapping variant; neither carries this check's replay key.

## Evidence
lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative -> 'Error: Check timed out after 60.0s'. The check creates an S3 report bucket, an execution role, an SQS queue and a function (REPORT_BUCKET/REPORT_PREFIX), then creates an ENABLED event-source-mapping with BatchSize=1 and waits for the first delivery's report object in order to size the subsequent no-delivery window; no verdict is ever reached, so the expected sequence (enabled delivery -> disabled window with no new report and the message retained -> re-enable delivers the message queued while disabled) is entirely unobserved.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Create an S3 bucket, an SQS queue, a Lambda execution role and a function configured with REPORT_BUCKET/REPORT_PREFIX that writes a report object per received record.
3. CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<queue arn>, BatchSize=1, Enabled=True) and send a message; wait for the report object to appear in the bucket (this is the baseline delivery that never completes).
4. UpdateEventSourceMapping(Enabled=False), wait for the mapping to read Disabled, send a second message and confirm for the latency-sized window that no new report object appears and the message remains in the queue.
5. UpdateEventSourceMapping(Enabled=True) and confirm the message queued while the mapping was disabled is delivered.
