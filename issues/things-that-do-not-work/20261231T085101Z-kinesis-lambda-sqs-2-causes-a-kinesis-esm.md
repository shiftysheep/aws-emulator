Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__lambda__sqs.kinesis-esm-bisect-narrows-the-on-failure-discard-to-the-poison-record kinesis__lambda__sqs.kinesis-esm-empty-item-identifier-rejected-as-partial-success-and-whole-batch-discarded
Issue-Key: kinesis__lambda__sqs.kinesis-esm-bisect-narrows-the-on-failure-discard-to-the-poison-record|run#47|AssertionError|assert time.monotonic() < end, (
Issue-Key: kinesis__lambda__sqs.kinesis-esm-empty-item-identifier-rejected-as-partial-success-and-whole-batch-discarded|run#41|AssertionError|assert time.monotonic() < end, f"no discard yet: {len(discards['blank'])}/{len(discards['named'])}"
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: ad24853d75aa395b2f2fc2ea3b0e5e4dc5cd6b64

# kinesis__lambda__sqs: 2 causes — a Kinesis ESM with BisectBatchOnFunctionError + an OnFailure destination never invokes the function at all, and a named ReportBatchItemFailures itemIdentifier never produces an OnFailure discard

> _Note: this issue was identified against the code base at commit `ad24853d75aa395b2f2fc2ea3b0e5e4dc5cd6b64`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Two net-new causes in the Kinesis event-source-mapping failure path. Both were reached with a mapping the emulator reported as State=Enabled and echoed the requested flags on, so the configuration call itself succeeded.

Cause 1 of 2: a Kinesis mapping with BisectBatchOnFunctionError=true and DestinationConfig.OnFailure never invokes the function.
AWS: Smithy — CreateEventSourceMapping.BisectBatchOnFunctionError "(Kinesis, DynamoDB Streams, Amazon MSK, and self-managed Apache Kafka) If the function returns an error, split the batch in two and retry"; DestinationConfig "(Kinesis, DynamoDB Streams, Amazon MSK, and self-managed Apache Kafka) A configuration object that specifies the destination of an event after Lambda processes it." An Enabled TRIM_HORIZON mapping over a shard holding committed records must poll the shard and invoke the function; on repeated function error it bisects to the throwing record and, once MaximumRetryAttempts is exhausted, writes a failure record to the OnFailure destination whose KinesisBatchInfo.startSequenceNumber and endSequenceNumber both name the throwing record, batchSize 1, requestContext.condition "RetryAttemptsExhausted" and responseContext.functionError "Unhandled".
Emulator: with a 1-shard stream carrying 4 committed records, BatchSize=10, MaximumBatchingWindowInSeconds=5, MaximumRetryAttempts=3, BisectBatchOnFunctionError=true and DestinationConfig={"OnFailure":{"Destination":<sqs arn>}}, the mapping reached State=Enabled and echoed BisectBatchOnFunctionError=true, yet after the full wait budget the trace queue held ZERO invocations and the OnFailure queue ZERO discards: "no settled outcome: invocations [], 0 discard(s)". The function was never invoked even once.
Why: a client watching its OnFailure queue to find the one bad record sees nothing at all — the stream is silently never consumed, so no record is processed, no record is discarded, and the mapping's Enabled state is a lie about whether it is polling.
Fix: the Lambda event-source-mapping poller for Kinesis sources — the mapping must start polling when it is Enabled regardless of BisectBatchOnFunctionError / DestinationConfig being set, and the OnFailure destination writer must emit the discard record once attempts are exhausted.
Traces: kinesis__lambda__sqs.kinesis-esm-bisect-narrows-the-on-failure-discard-to-the-poison-record.

Cause 2 of 2: with FunctionResponseTypes=["ReportBatchItemFailures"], a response naming a real sequence number in batchItemFailures never reaches the OnFailure destination.
AWS: Smithy — CreateEventSourceMapping.FunctionResponseTypes "(Kinesis, DynamoDB Streams, Amazon MSK, self-managed Apache Kafka, and Amazon SQS) A list of current response type enums applied to the event source mapping." With ReportBatchItemFailures enabled, a response whose batchItemFailures names a record's sequence number retries only the suffix of the batch starting at that record; when MaximumRetryAttempts is exhausted that suffix is written to the OnFailure destination with KinesisBatchInfo.startSequenceNumber = the reported record's sequence number, endSequenceNumber = the batch's last sequence number, batchSize = the number of records in that suffix, and requestContext.condition "RetryAttemptsExhausted". (A blank/empty itemIdentifier is instead treated as an invalid report and the WHOLE batch is retried and then discarded — that leg does work.)
Emulator: two mappings over the same 4/5-record stream, BatchSize=10, MaximumBatchingWindowInSeconds=5, MaximumRetryAttempts=1, FunctionResponseTypes=["ReportBatchItemFailures"], each with its own OnFailure SQS destination. The mapping whose handler returns {"batchItemFailures":[{"itemIdentifier":""}]} produced 1 discard; the mapping whose handler returns a real sequenceNumber produced 0 discards within the budget: "no discard yet: 1/0". The named-identifier partial-batch report is therefore either never honoured as a failure or its retry suffix never exhausts MaximumRetryAttempts, so the OnFailure destination is never written.
Why: ReportBatchItemFailures exists so a consumer can checkpoint the records it did process and have only the suffix retried, then land in the failure destination. A client gets no discard record at all, so the failed suffix is invisible and the records are neither retried to exhaustion nor reported — silent data loss from the client's point of view.
Fix: the Lambda event-source-mapping poller's partial-batch-response handling for Kinesis sources — parse batchItemFailures, map a named itemIdentifier to the record's position, retry from that record onward, count those attempts against MaximumRetryAttempts, and on exhaustion write the KinesisBatchInfo failure record (start = reported sequence number, end = batch's last sequence number, batchSize = suffix length, condition "RetryAttemptsExhausted") to the OnFailure destination.
Traces: kinesis__lambda__sqs.kinesis-esm-empty-item-identifier-rejected-as-partial-success-and-whole-batch-discarded.

## Evidence
Cause 1 — check kinesis__lambda__sqs.kinesis-esm-bisect-narrows-the-on-failure-discard-to-the-poison-record:
Expected (AWS): the function is invoked with the 4 committed records, the failing batch bisects down to the single throwing record, every other record succeeds, and one OnFailure record arrives with KinesisBatchInfo (start=end=<poison sequence number>, batchSize=1), requestContext.condition="RetryAttemptsExhausted", responseContext.functionError="Unhandled".
Actual (emulator): AssertionError: no settled outcome: invocations [], 0 discard(s) — mapping State=Enabled, BisectBatchOnFunctionError echoed true, but zero invocations and zero discards within the 240 s budget.

Cause 2 — check kinesis__lambda__sqs.kinesis-esm-empty-item-identifier-rejected-as-partial-success-and-whole-batch-discarded:
Expected (AWS): both mappings eventually write one OnFailure record each — the blank-identifier mapping with (seqs[0], seqs[-1], 5) and the named mapping with (seqs[2], seqs[-1], 3), each requestContext.condition="RetryAttemptsExhausted"; the named mapping's invocations carry the full batch and then only the suffix from the reported record.
Actual (emulator): AssertionError: no discard yet: 1/0 — the blank-identifier mapping produced 1 discard, the named-sequence-number mapping produced none within the 240 s budget.

## Steps to Reproduce
Cause 1:
1. CreateStream ShardCount=1; PutRecords 4 records {"n":0..3} on one PartitionKey.
2. CreateQueue twice (trace, discard); CreateFunction whose handler SendMessage's its batch to the trace queue and raises ValueError when n == 2 is in the batch.
3. CreateEventSourceMapping(EventSourceArn=<stream arn>, StartingPosition=TRIM_HORIZON, BatchSize=10, MaximumBatchingWindowInSeconds=5, MaximumRetryAttempts=3, BisectBatchOnFunctionError=true, DestinationConfig={OnFailure:{Destination:<discard queue arn>}}).
4. Wait for GetEventSourceMapping State == Enabled, then drain both queues.
Observed: trace queue stays empty — the function is never invoked — and the discard queue stays empty.

Cause 2:
1. CreateStream ShardCount=1; PutRecords 5 records {"n":0..4}.
2. CreateQueue x3 (trace, fail-blank, fail-named). CreateFunction twice: MODE=blank returns {"batchItemFailures":[{"itemIdentifier":""}]}; MODE=named returns {"batchItemFailures":[{"itemIdentifier":<sequenceNumber of n==2>}]}.
3. CreateEventSourceMapping for each (StartingPosition=TRIM_HORIZON, BatchSize=10, MaximumBatchingWindowInSeconds=5, MaximumRetryAttempts=1, FunctionResponseTypes=["ReportBatchItemFailures"], DestinationConfig={OnFailure:{Destination:<its fail queue arn>}}).
4. Drain both fail queues until each has a record.
Observed: fail-blank receives one record; fail-named never receives any.
