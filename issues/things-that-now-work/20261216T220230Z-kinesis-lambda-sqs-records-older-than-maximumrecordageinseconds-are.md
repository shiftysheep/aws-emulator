Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__lambda__sqs.kinesis-esm-records-past-the-age-limit-at-first-read-skip-the-function-to-the-on-failure-queue
Issue-Key: kinesis__lambda__sqs.kinesis-esm-records-past-the-age-limit-at-first-read-skip-the-function-to-the-on-failure-queue|_first#29|AssertionError|assert time.monotonic() < deadline, f"no {what} arrived in {_WAIT_S:.0f}s"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# kinesis__lambda__sqs: records older than MaximumRecordAgeInSeconds are never routed to the event source mapping's on-failure destination

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping (Kinesis, MaximumRecordAgeInSeconds / DestinationConfig.OnFailure)

## Description
Cause 1 of 1: a Kinesis event source mapping that skips records past its age limit writes nothing to its on-failure destination.

AWS: recorded behaviour only (the discard behaviour of MaximumRecordAgeInSeconds). When the first read of a shard returns records older than MaximumRecordAgeInSeconds, the mapping skips them without invoking the function and writes one on-failure record per skipped batch to DestinationConfig.OnFailure (an SQS queue here), carrying the shard/sequence-number pointers of the skipped batch; the function then sees only the fresh record, which produces no on-failure record.

Emulator: nothing arrived on the on-failure queue within 300s (`no on-failure record arrived in 300s`), so the aged records were silently dropped with no record of the skip.

Why: a client that relies on the on-failure destination to account for every record loses the aged ones without trace — the skip is undetectable, so data loss looks like no data at all.

Fix: the Lambda event source mapping poller for Kinesis — when a batch is discarded for exceeding MaximumRecordAgeInSeconds, emit the on-failure record (with the batch's shard and sequence-number pointers) to DestinationConfig.OnFailure.

Traces: kinesis__lambda__sqs.kinesis-esm-records-past-the-age-limit-at-first-read-skip-the-function-to-the-on-failure-queue.

## Evidence
Expected: one on-failure record naming the skipped batch's pointers on the OnFailure queue, and no invocation of the function for the aged records.
Actual: AssertionError: no on-failure record arrived in 300s.

## Steps to Reproduce
1. Create a Kinesis stream, put records, and wait until they are older than the age limit you will configure.
2. CreateEventSourceMapping for a function with MaximumRecordAgeInSeconds set below the records' age, StartingPosition TRIM_HORIZON, and DestinationConfig.OnFailure pointing at an SQS queue.
3. Poll the on-failure queue: no record ever arrives.
