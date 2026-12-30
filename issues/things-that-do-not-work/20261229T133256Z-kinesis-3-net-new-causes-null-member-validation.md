Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.put-record-omitting-data-blob-rejected kinesis.put-records-entry-without-data-rejects-whole-batch kinesis.get-records-with-another-streams-arn-than-the-iterators-rejected kinesis.put-record-ordering-hint-on-auto-distribution-stream-rejected
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.put-record-omitting-data-blob-rejected|run#15|AssertionError|assert got == _NULL_DATA, f"PutRecord with no Data member gave {got!r}, expected {_NULL_DATA!r}"
Issue-Key: kinesis.put-records-entry-without-data-rejects-whole-batch|run#14|AssertionError|assert got == _THIRD_ENTRY_NULL_DATA, (
Issue-Key: kinesis.get-records-with-another-streams-arn-than-the-iterators-rejected|run#14|AssertionError|assert got == want, f"GetRecords with another stream's ARN answered {got!r}, expected {want!r}"
Issue-Key: kinesis.put-record-ordering-hint-on-auto-distribution-stream-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the put to be refused, but it was accepted: {result!r}")
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 9482deede1daa983283bb5217171a12bcdc9a2cf

# kinesis: 3 net-new causes — null-member validation sentences drop the "null" token, the GetRecords ARN/iterator-mismatch refusal is emulator-worded, and an ordering hint on an AUTO-distribution stream is accepted

> _Note: this issue was identified against the code base at commit `9482deede1daa983283bb5217171a12bcdc9a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
Three net-new root causes in the kinesis group. Each needs its own fix.

Cause 1 of 3: the required-member (null) ValidationException sentence omits AWS's `null` value token.
AWS: Smithy `PutRecordInput$Data` is `required: true` (blob, @length 0..10485760) and `PutRecordsRequestEntry$Data` is `required: true`. A request that omits the member is refused 400 `ValidationException` whose message is AWS's framework sentence: fixed text `"1 validation error detected: Value null at '<path>' failed to satisfy constraint: Member must not be null"`, where `<path>` is the variable part — the lowerCamel member path of the offending member taken from the request (`data` for PutRecord, `records.<1-based index>.member.data` for the entry inside PutRecords). The literal word `null` stands for the absent value and is part of the fixed text for a nullability violation.
Emulator: the same refusal is served with the value half dropped — `ValidationException` / `"1 validation error detected: Value at 'data' failed to satisfy constraint: Member must not be null"` and `"1 validation error detected: Value at 'records.3.member.data' failed to satisfy constraint: Member must not be null"`. Code and status are right; only the sentence diverges (the `null` token is missing between `Value` and `at`).
Why: a client (or a test fixture) that matches AWS's nullability sentence does not recognise the refusal, and the message no longer states that the member carried no value at all rather than a bad one. The same defect class has already been filed and fixed for other services (e.g. 20261225T093127Z-cloudfront-5-net-new-causes-a-null-member.md, 20261212T181624Z-dynamodb-iot-createtopicrule-s-required-member-validation-message.md), so the kinesis crate's own validation formatter still renders it the old way.
Fix: the kinesis input-validation / ValidationException message formatter that renders nullability violations (shared by PutRecord and the PutRecords entry list — the path is already correct, only the rendered value token is missing).
Traces: kinesis.put-record-omitting-data-blob-rejected, kinesis.put-records-entry-without-data-rejects-whole-batch

Cause 2 of 3: GetRecords refuses a StreamARN that names a stream other than the shard iterator's with an emulator-authored message.
AWS: Smithy `GetRecords` takes `ShardIterator` (required) and an optional `StreamARN`; when the two disagree the call is refused 400 `InvalidArgumentException` with AWS's sentence, fixed text `"Input stream name <A> doesn't match the inferred name in stream arn <B>"`, where `<A>` is the stream name the shard iterator was issued for and `<B>` is the stream name inferred from the `StreamARN` the request carried — both variable parts taken from the request and the emulator's state.
Emulator: the error code is right but the message is its own prose: `InvalidArgumentException` / `"StreamARN names a different stream than the ShardIterator does; the iterator already identifies the stream its position is in"`. It names neither stream, so nothing in the message is derived from the request.
Why: callers and operators that parse or log the refusal cannot tell which two streams disagreed, and any client matching AWS's wording treats the refusal as a different error.
Fix: the kinesis GetRecords handler's StreamARN/iterator cross-check refusal message.
Traces: kinesis.get-records-with-another-streams-arn-than-the-iterators-rejected

Cause 3 of 3: PutRecord carrying SequenceNumberForOrdering is ACCEPTED on a stream whose RecordDistributionStrategy is AUTO.
AWS: `RecordDistributionStrategy` is modelled with values `AUTO` and `USER_PARTITION_KEY`; the model documents that under `AUTO` "the partition key is optional and any value you provide is ignored" because "Amazon Kinesis Data Streams distributes records across shards using service-managed algorithms", i.e. records are not ordered by partition key. Per AWS's service-managed-partition-key producing-errors documentation a PutRecord that carries the ordering hint `SequenceNumberForOrdering` on such a stream is refused 400 `InvalidArgumentException` with the message `"SequenceNumberForOrdering is not supported for streams using the AUTO record distribution strategy, where records are not ordered by partition key."` (fixed text, no variable parts), and nothing is stored. Once the stream is moved back to `USER_PARTITION_KEY` via UpdateStreamRecordDistributionStrategy the identical put is accepted.
Emulator: the hinted put is accepted with HTTP 200 and a ShardId/SequenceNumber (`{'ShardId': 'shardId-...', 'SequenceNumber': '...'}`), so the record is stored and no refusal is produced at all.
Why: a producer keeping strictly increasing sequence numbers per partition key gets silent acceptance of a guarantee the stream cannot provide — the emulator reports success for an ordering contract AUTO distribution does not honour, instead of the documented refusal that tells the producer to stop sending the hint.
Fix: the kinesis PutRecord handler's validation — reject `SequenceNumberForOrdering` when the target stream's stored RecordDistributionStrategy is `AUTO`, and store nothing for the refused call.
Traces: kinesis.put-record-ordering-hint-on-auto-distribution-stream-rejected

## Evidence
Cause 1:
- kinesis.put-record-omitting-data-blob-rejected — AssertionError: PutRecord with no Data member gave ('ValidationException', "1 validation error detected: Value at 'data' failed to satisfy constraint: Member must not be null"), expected ('ValidationException', "1 validation error detected: Value null at 'data' failed to satisfy constraint: Member must not be null")
- kinesis.put-records-entry-without-data-rejects-whole-batch — AssertionError: PutRecords with a Data-less third entry gave ('ValidationException', "1 validation error detected: Value at 'records.3.member.data' failed to satisfy constraint: Member must not be null"), expected (same sentence with "Value null at").

Cause 2:
- kinesis.get-records-with-another-streams-arn-than-the-iterators-rejected — AssertionError: GetRecords with another stream's ARN answered ('InvalidArgumentException', 'StreamARN names a different stream than the ShardIterator does; the iterator already identifies the stream its position is in'), expected ('InvalidArgumentException', "Input stream name <iterator's stream> doesn't match the inferred name in stream arn <other stream>").

Cause 3:
- kinesis.put-record-ordering-hint-on-auto-distribution-stream-rejected — AssertionError: expected the put to be refused, but it was accepted: {'ShardId': 'shardId-000000000001', 'SequenceNumber': '...', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}. Expected ('InvalidArgumentException', 'SequenceNumberForOrdering is not supported for streams using the AUTO record distribution strategy, where records are not ordered by partition key.') and the payload not stored.

## Steps to Reproduce
Boot the emulator and replay the four checks in trace_ids.
Cause 1: create a 1-shard PROVISIONED stream; with botocore parameter validation disabled call PutRecord(StreamARN=arn, PartitionKey='no-data') with no Data, and PutRecords(StreamARN=arn, Records=[{...Data}, {...Data}, {'PartitionKey': 'broken-2'}]) whose third entry has no Data; compare the ValidationException message to AWS's "Value null at '<path>'" sentence.
Cause 2: create two 1-shard streams, PutRecord into the first, GetShardIterator on it, then GetRecords(ShardIterator=<first stream's iterator>, StreamARN=<second stream's ARN>) and read the InvalidArgumentException message.
Cause 3: CreateStream with StreamModeDetails ON_DEMAND and RecordDistributionStrategy='AUTO', wait until the summary reports ACTIVE with RecordDistributionStrategy AUTO, PutRecord once without the hint to obtain a sequence number, then PutRecord with SequenceNumberForOrdering=<that sequence number>; it is accepted 200 instead of refused, and the payload becomes readable on the stream.
