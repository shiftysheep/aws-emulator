Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__stepfunctions.sdk-put-record-task-on-a-missing-stream-rejected-while-the-live-stream-receives kinesis__stepfunctions.sdk-put-record-task-partition-key-over-256-characters-rejected-while-256-is-written
Issue-Key: kinesis__stepfunctions.sdk-put-record-task-on-a-missing-stream-rejected-while-the-live-stream-receives|run#19|AssertionError|assert good["path"] == "written", f"the live stream took path {good['path']!r}: {good.get('err')!r}"
Issue-Key: kinesis__stepfunctions.sdk-put-record-task-partition-key-over-256-characters-rejected-while-256-is-written|run#21|AssertionError|assert ok["state"] == "appended", f"the 256-character key failed: {ok.get('failure')!r}"
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# kinesis__stepfunctions: every aws-sdk:kinesis:putRecord task fails with Kinesis.SerializationException (400) — the Step Functions SDK integration does not serialize PutRecord's Data blob the way Kinesis accepts

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
Cause 1 of 1: a Step Functions task whose Resource is arn:aws:states:::aws-sdk:kinesis:putRecord is refused by Kinesis with SerializationException, even for a request that is entirely valid.
AWS: the aws-sdk integration issues a real PutRecord on the caller's behalf. With Parameters {"StreamName.$": "$.stream", "PartitionKey.$": "$.key", "Data.$": "$.data"} and a string taken from the execution input, the record is written: the task result carries SequenceNumber and ShardId, and a shard reader sees Data equal to the UTF-8 bytes of that string and PartitionKey equal to the key sent (Smithy kinesis#PutRecord: Data is a blob, PartitionKey @length 1..256 — a 256-character key is inside the bound and must be written). Only a genuinely bad request is faulted, and then under that error's own name: a missing stream surfaces to the state's catcher as Kinesis.ResourceNotFoundException with Cause "Stream <name> under account <account-id> not found. (Service: Kinesis, Status Code: 400) …", and a 257-character PartitionKey as the corresponding validation error.
Emulator: every putRecord task — including the positive control on a live, ACTIVE stream with a 1-character-class partition key, and the 256-character-key case that must be written — is caught as Error "Kinesis.SerializationException" with Cause "Kinesis refused the 'PutRecord' call with SerializationException (Service: Kinesis, Status Code: 400) (SDK Attempt Count: 1)". So the task never reaches the Kinesis behaviour it is meant to exercise and no record is ever written.
Hypothesis: the SDK-integration request builder does not base64-encode the blob member Data before putting it on the wire (or sends it with the wrong JSON type), so the Kinesis front door rejects the body as unparseable. The failure is independent of the stream's existence and of the partition key's length, which is what a body-level serialization fault looks like.
Why: the whole aws-sdk:kinesis:* integration is unusable — a workflow that writes to Kinesis fails on its happy path, and because the fault is a SerializationException rather than the operation's own error, Catch/Retry rules keyed on Kinesis.ResourceNotFoundException or on a validation error never fire. A caller cannot distinguish "my request was wrong" from "the integration is broken".
Fix: the Step Functions aws-sdk task integration's downstream request serializer (blob-member encoding for the generated Kinesis client call), and/or the Kinesis PutRecord deserializer that rejects it.
Traces: kinesis__stepfunctions.sdk-put-record-task-on-a-missing-stream-rejected-while-the-live-stream-receives, kinesis__stepfunctions.sdk-put-record-task-partition-key-over-256-characters-rejected-while-256-is-written.

## Evidence
Positive control on a live ACTIVE stream (input {"stream": <live stream>, "key": "order-17", "data": "first payload for the live stream"}), retried 8 times for role propagation: "the live stream took path 'elsewhere': {'Error': 'Kinesis.SerializationException', 'Cause': \"Kinesis refused the 'PutRecord' call with SerializationException (Service: Kinesis, Status Code: 400) (SDK Attempt Count: 1)\"}" — expected path 'written' with a SequenceNumber/ShardId result and the shard holding the payload bytes under PartitionKey 'order-17'.
The at-limit key case: "the 256-character key failed: {'Error': 'Kinesis.SerializationException', 'Cause': \"Kinesis refused the 'PutRecord' call with SerializationException (Service: Kinesis, Status Code: 400) (SDK Attempt Count: 1)\"}" — expected state 'appended' (PartitionKey @length max 256 admits it).
The direct Kinesis API in the same checks works: DescribeStreamSummary on the never-created stream correctly answers ResourceNotFoundException 'Stream <name> under account <account-id> not found.', so the divergence is confined to the request the SDK integration builds.

## Steps to Reproduce
1. Create a Kinesis stream (ShardCount=1) and wait for ACTIVE. Create an IAM role trusted by states.amazonaws.com with an inline kinesis:PutRecord grant on the stream ARN.
2. Create an EXPRESS state machine whose single Task has Resource 'arn:aws:states:::aws-sdk:kinesis:putRecord', Parameters {"StreamName.$": "$.stream", "PartitionKey.$": "$.key", "Data.$": "$.data"}, ResultSelector {"seq.$": "$.SequenceNumber", "shard.$": "$.ShardId"} and a Catch on States.ALL.
3. StartSyncExecution with input {"stream": "<the live stream>", "key": "order-17", "data": "first payload for the live stream"}.
4. Observe the catcher result: expected the task to succeed with SequenceNumber/ShardId (and GetShardIterator AT_SEQUENCE_NUMBER + GetRecords to show Data = b'first payload for the live stream', PartitionKey = 'order-17'); observed Error 'Kinesis.SerializationException' / Status Code 400.
5. Repeat with a 256-character PartitionKey (must be written) and with a stream name that was never created (must fault as Kinesis.ResourceNotFoundException, not SerializationException).
