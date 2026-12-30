Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__lambda__sqs.kinesis-esm-bisect-narrows-the-on-failure-discard-to-the-poison-record kinesis__lambda__sqs.kinesis-esm-empty-item-identifier-rejected-as-partial-success-and-whole-batch-discarded
Issue-Key: kinesis__lambda__sqs.kinesis-esm-bisect-narrows-the-on-failure-discard-to-the-poison-record|run#47|AssertionError|assert time.monotonic() < end, (
Issue-Key: kinesis__lambda__sqs.kinesis-esm-empty-item-identifier-rejected-as-partial-success-and-whole-batch-discarded|run#41|AssertionError|assert time.monotonic() < end, f"no discard yet: {len(discards['blank'])}/{len(discards['named'])}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 21b5ee04752c1c61ac384eda50036e7caee6638d

# Kinesis event source mappings never settle a failing batch: no invocations at all under BisectBatchOnFunctionError, and a named partial-batch failure is never discarded

> _Note: this issue was identified against the code base at commit `21b5ee04752c1c61ac384eda50036e7caee6638d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Two causes in the Kinesis event-source-mapping poller.

Cause 1 of 2: a mapping with BisectBatchOnFunctionError never invokes the function, so no bisect and no on-failure discard ever happen.
AWS: a Kinesis ESM with BisectBatchOnFunctionError=true, a retry limit and an on-failure destination invokes the function on each batch; on a function error it splits the batch and retries the halves, converging on the poison record, and finally writes ONE discard record naming just that record's sequence number to the destination. Recorded behavior only; the recording shows a sequence of invocations and exactly one discard.
Emulator: the check polls to its budget with "no settled outcome: invocations [], 0 discard(s)" — the function is never invoked once, so neither the bisect nor the discard occurs.
Why: the whole poison-pill story of a stream consumer is inert — a bad record neither narrows nor gets discarded, and an operator watching the on-failure queue sees nothing while the stream silently stalls.
Fix: the Kinesis ESM poller (invocation of the mapped function and the bisect/discard path), not the destination writer.
Traces: kinesis__lambda__sqs.kinesis-esm-bisect-narrows-the-on-failure-discard-to-the-poison-record.

Cause 2 of 2: a ReportBatchItemFailures response naming a real itemIdentifier never leads to a discard, while the blank-identifier sibling does.
AWS: when a Kinesis ESM handler answers with batchItemFailures naming a sequence number, the records from that one onward are retried; once the retry limit (or record age) is exhausted the failed records are written to the on-failure destination as a discard record. A response whose itemIdentifier is EMPTY is invalid and fails the whole batch instead. Recorded behavior only; the recording shows a discard for both the blank-identifier batch and the named one.
Emulator: times out with "no discard yet: 1/0" — the blank-identifier mapping produced its discard, but the mapping whose handler named a real itemIdentifier never produced one, so the named record is neither retried to exhaustion nor discarded.
Why: a consumer that uses partial batch responses loses its failing records with no destination record — the data is dropped silently rather than parked for inspection.
Fix: the Kinesis ESM partial-batch-response handling (retry accounting for a named itemIdentifier and the hand-off to the on-failure destination).
Traces: kinesis__lambda__sqs.kinesis-esm-empty-item-identifier-rejected-as-partial-success-and-whole-batch-discarded.

Related but not covering: the resolved issue 20261216T220230Z-kinesis-lambda-sqs-records-older-than-maximumrecordageinseconds-are.md addressed the MaximumRecordAgeInSeconds route to the on-failure destination; these two causes are the function-error/bisect and partial-batch-response routes.

## Evidence
Cause 1 — Expected: a bisecting mapping invokes the function repeatedly and writes exactly one discard naming the poison record. Actual: "no settled outcome: invocations [], 0 discard(s)".
Cause 2 — Expected: both the blank-identifier batch and the named-identifier batch end in a discard record on the on-failure destination. Actual: "no discard yet: 1/0" (blank=1 discard, named=0).

## Steps to Reproduce
Cause 1: create a Kinesis stream, a function that throws on one record, and an ESM with BisectBatchOnFunctionError=true, MaximumRetryAttempts set and an SQS on-failure destination; put a batch holding the poison record. No invocation and no discard ever appear.
Cause 2: create two mappings whose handlers answer batchItemFailures with (a) an empty itemIdentifier and (b) a real sequence number; put records for both. Only (a) produces a discard record.
