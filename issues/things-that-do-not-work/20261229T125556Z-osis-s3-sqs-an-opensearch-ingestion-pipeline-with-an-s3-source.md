Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: osis__s3__sqs.s3-sqs-source-ingests-only-objects-the-notification-announces
Issue-Key: osis__s3__sqs.s3-sqs-source-ingests-only-objects-the-notification-announces|_await_lines#30|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.osis#AmazonOpenSearchIngestionService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 21b5ee04752c1c61ac384eda50036e7caee6638d

# An OpenSearch Ingestion pipeline with an s3 source reading SQS notifications ingests nothing — the sink stays empty

> _Note: this issue was identified against the code base at commit `21b5ee04752c1c61ac384eda50036e7caee6638d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipeline

## Description
One cause.

Cause 1 of 1: an osis pipeline whose s3 source consumes S3 event notifications from an SQS queue never reads the announced objects, so nothing is written to its sink.

AWS: an OpenSearch Ingestion pipeline configured with an s3 source and sqs.queue_url polls the queue, reads each object the notification announces (and only those), and writes their lines to the pipeline's sink. Recorded behavior only; the recording shows the announced objects' lines appearing in the sink and the unannounced object's lines absent.

Emulator: the sink is empty for the whole budget — "lines ['first-<id>', 'second-<id>'] never reached the sink; it holds []" — so the positive half never happens and the negative half (an object not announced must not be ingested) is indistinguishable from total silence.

Why: an ingestion pipeline is a no-op: every object event is acknowledged into a void, so a consumer reading the sink sees no data at all and cannot tell a mis-filtered pipeline from a dead one.

Fix: the osis pipeline runtime's s3/sqs source — consume the queue's notifications and write the announced objects to the configured sink.

Traces: osis__s3__sqs.s3-sqs-source-ingests-only-objects-the-notification-announces.

## Evidence
Expected (AWS): the sink holds the lines of each object announced under the notified prefix.
Actual (emulator): "lines ['first-5189f7257cbc491a99d9bc8f2a31f838', 'second-5189f7257cbc491a99d9bc8f2a31f838'] never reached the sink; it holds []".

## Steps to Reproduce
1. Create a bucket with an SQS notification on the announced prefix, and an osis pipeline whose s3 source names that queue, writing to an S3 sink.
2. Put objects under the announced prefix (and one outside it).
3. Poll the sink: nothing is ever written.
