Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__pipes__sqs.kinesis-source-over-age-record-goes-to-the-dead-letter-queue-not-the-target
Issue-Key: kinesis__pipes__sqs.kinesis-source-over-age-record-goes-to-the-dead-letter-queue-not-the-target|run#27|AssertionError|raise AssertionError("the over-age record never reached the dead-letter queue")
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: 11eb4330505ddafaeacd628ac7e03e71e076e4e6

# kinesis__pipes__sqs: a Kinesis-source pipe never writes an over-age record to its DeadLetterConfig queue — MaximumRecordAgeInSeconds produces no dead letter

> _Note: this issue was identified against the code base at commit `11eb4330505ddafaeacd628ac7e03e71e076e4e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One root cause.

Cause 1 of 1: a pipe whose KinesisStreamParameters set MaximumRecordAgeInSeconds together with a DeadLetterConfig discards the over-age record without ever sending a dead-letter message to the configured queue.

AWS: Smithy com.amazonaws.pipes#PipeSourceKinesisStreamParameters models `MaximumRecordAgeInSeconds` (@range min -1 max 604800, documented "Discard records older than the specified age. The default value is -1, which sets the maximum age to infinite") and `DeadLetterConfig` ("Define the target queue to send dead-letter queue events to"), whose `Arn` member may be an SQS queue or SNS topic for Kinesis and DynamoDB stream sources. When a record at the shard iterator is older than the configured age, EventBridge Pipes does not deliver it to the target; it sends a dead-letter event describing the discarded batch to the DeadLetterConfig target and advances past it, so a fresher record behind it in the same shard is delivered to the target normally. The dead-letter event body itself is not in the Smithy model — recorded behavior only: the recording shows a JSON body carrying `KinesisBatchInfo` with `streamArn`, `shardId`, `startSequenceNumber`, `endSequenceNumber` and `batchSize` for the discarded batch, and a `context` object `{"partnerResourceArn": <the pipe's Arn>, "condition": "RecordAgeExceeded"}`. Every value in those members comes from the request and the emulator's own state (the stream's ARN, the record's shard and sequence numbers, the pipe's ARN); the condition string `RecordAgeExceeded` is fixed text.

Emulator: the pipe reaches RUNNING and DescribePipe reads back both MaximumRecordAgeInSeconds and DeadLetterConfig correctly, and the FRESH record behind the stale one is delivered to the SQS target — so the poller did advance past the over-age record. But no message ever arrives in the dead-letter queue: the check drains the DLQ until its 120 s budget is exhausted and fails with `AssertionError: the over-age record never reached the dead-letter queue`. The over-age record is therefore silently dropped: the age limit is honoured for target delivery but the dead-letter leg of it is not implemented.

Why: a client relying on AWS's behavior loses the record with no signal at all. The dead-letter queue is the only place a discarded batch is reported, so consumers that reconcile or replay discarded records (and any alarm on DLQ depth) see an empty queue and conclude nothing was dropped, while the data is gone. It also makes `condition: RecordAgeExceeded` and the `KinesisBatchInfo` sequence range — the only means of identifying WHICH records were discarded — unobservable.

Fix: the pipes data-plane Kinesis stream-source poller — where it applies MaximumRecordAgeInSeconds and skips the batch, it must additionally emit the dead-letter event to the pipe's SourceParameters.KinesisStreamParameters.DeadLetterConfig.Arn target, populating KinesisBatchInfo from the discarded batch and context from the pipe's ARN with condition RecordAgeExceeded.

Traces: check kinesis__pipes__sqs.kinesis-source-over-age-record-goes-to-the-dead-letter-queue-not-the-target (group stream-source, plane:data, axis:negative-delivery, timing:real-time).

## Evidence
Check kinesis__pipes__sqs.kinesis-source-over-age-record-goes-to-the-dead-letter-queue-not-the-target, assertion at line 213/628 of the check.

Scenario: put a 'stale' record into a 1-shard PROVISIONED stream, wait until it is older than MaximumRecordAgeInSeconds (+15 s) BEFORE the pipe exists, then CreatePipe with SourceParameters.KinesisStreamParameters = {StartingPosition: TRIM_HORIZON, BatchSize: 1, MaximumRecordAgeInSeconds: <max age>, DeadLetterConfig: {Arn: <dlq arn>}}; once RUNNING, put a 'fresh' record behind it.

Expected: the target queue receives only the fresh record, and the dead-letter queue receives one message whose KinesisBatchInfo start/endSequenceNumber are the stale record's, shardId is its shard, streamArn is the stream, batchSize is 1, and whose context is {"partnerResourceArn": <pipe arn>, "condition": "RecordAgeExceeded"}.

Actual: DescribePipe reads back MaximumRecordAgeInSeconds and DeadLetterConfig as configured, and the fresh record IS delivered to the target (the first wait loop completes, proving the stale record was already passed over), but draining the dead-letter queue yields nothing for the full 120 s budget:
  AssertionError: the over-age record never reached the dead-letter queue
The over-age record is dropped with no dead letter and no other trace.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a Kinesis stream (ShardCount=1, StreamMode PROVISIONED) and two SQS queues (target and dlq), plus an IAM role allowing the pipe to read the stream and send to both queues.
3. PutRecord a 'stale' record and wait until its arrival time is older than the age limit you will configure.
4. CreatePipe with Source=<stream arn>, Target=<target queue arn>, RoleArn=<role arn>, SourceParameters.KinesisStreamParameters={StartingPosition: 'TRIM_HORIZON', BatchSize: 1, MaximumRecordAgeInSeconds: <max age>, DeadLetterConfig: {Arn: <dlq arn>}}; poll DescribePipe until CurrentState is RUNNING.
5. PutRecord a 'fresh' record into the same stream.
6. Drain the target queue: only the fresh record arrives (correct).
7. Drain the dead-letter queue: no message ever arrives. Expected one dead-letter event for the discarded stale batch with KinesisBatchInfo and context.condition='RecordAgeExceeded'.
8. Re-replay check kinesis__pipes__sqs.kinesis-source-over-age-record-goes-to-the-dead-letter-queue-not-the-target to confirm the fix.
