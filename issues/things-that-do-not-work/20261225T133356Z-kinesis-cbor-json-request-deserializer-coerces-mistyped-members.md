Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-cbor-error-encoding-and-serialization-exception
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-cbor-error-encoding-and-serialization-exception kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|PutRecord|4xx->2xx|$.Message
Issue-Key: kinesis|PutRecord|4xx->2xx|$.__type
Issue-Key: kinesis|PutRecord|4xx->2xx|status
Issue-Key: kinesis|GetRecords|2xx->2xx|$.Records[*]
Issue-Key: kinesis|GetShardIterator|4xx->2xx|$.Message
Issue-Key: kinesis|GetShardIterator|4xx->2xx|$.__type
Issue-Key: kinesis|GetShardIterator|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: a2879f7605b296459659116e176fa0321e333cfc

# kinesis CBOR/JSON request deserializer coerces mistyped members instead of refusing with SerializationException

> _Note: this issue was identified against the code base at commit `a2879f7605b296459659116e176fa0321e333cfc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
This issue bundles 3 net-new root causes that share ONE fault: the emulator's awsJson1_1/CBOR request deserializer for Kinesis accepts a member whose WIRE TYPE does not match the modelled shape — it silently coerces the value and dispatches the operation — where AWS's deserializer refuses the request before the handler runs with HTTP 400, __type 'SerializationException' and a message naming the offending value or Java source type and the target wire type. Two causes are the direct refusals that never happen (PutRecord with a non-blob Data, GetShardIterator with an integer at a timestamp member); the third is the state damage the first one leaves behind, which is a separate replayed divergence on a different step and must be re-verified separately.

Shared model evidence (smithy_query query=operation operation=PutRecord,GetShardIterator, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): PutRecordInput$Data targets a blob (required, @length 0..10485760); GetShardIteratorInput$Timestamp targets a timestamp. Neither operation models SerializationException among its errors (PutRecord: AccessDenied/DryRunOperation/InternalFailure/InvalidArgument/KMS*/ProvisionedThroughputExceeded/ResourceNotFound; GetShardIterator: AccessDenied/DryRunOperation/InternalFailure/InvalidArgument/ProvisionedThroughputExceeded/ResourceNotFound) — exactly as expected, because SerializationException is the protocol-level framing error raised by the deserializer AHEAD of handler dispatch, not a modelled operation error. The status, error code and message texts are recorded behavior only.

Message templates (both recorded): __type 'SerializationException' with $.Message (capital M, the awsJson framing-error casing), and the text is AWS's deserializer wording: for a value that cannot be read into a blob member it is "'<value>' can not be converted to a ByteBuffer" — fixed text "' can not be converted to a ByteBuffer" with the offending request value quoted; for a value that cannot be read into a timestamp member it is "class <java source type> can not be converted to a Timestamp" — fixed text "class " ... " can not be converted to a Timestamp" with the Java type of the received wire value (an integral number deserializes as java.lang.Long). No request id, stream name or timestamp belongs in either template.

Why (common): a client that sends a wrongly typed member gets a 200 and believes the call succeeded. Worse, the emulator's acceptance is not inert — it admits unrepresentable data into stream state (cause 2), so a subsequent well-formed GetRecords returns a record AWS would never have stored and an SDK decoding Data as a blob sees a value that never went through blob encoding. Nothing in the client surfaces the protocol error that AWS makes impossible to miss.

Fix (common): the service's request deserialization layer (the awsJson1_1/CBOR input decoder shared by the Kinesis operation handlers), before handler dispatch: a member whose wire value cannot be read into the modelled shape must abort the request with 400 / __type 'SerializationException' / $.Message in the wording above, instead of being coerced into the handler's input.

Cause 1 of 3: PutRecord with a Data member carried as a text value instead of a blob/byte string.
  AWS:      400, __type 'SerializationException', $.Message "'<value>' can not be converted to a ByteBuffer" (recorded behavior only; the quoted value is the request's own Data value, the rest is fixed text). Smithy: PutRecordInput$Data targets a blob, required, @length 0..10485760.
  Emulator: 200 with a normal PutRecordOutput — no __type and no Message at all; the mistyped value is coerced and the record is accepted.
  Why:      the caller's malformed request is reported as a success, so a type bug in a client's encoder is never surfaced, and the stream is polluted (see cause 2).
  Fix:      the shared request deserializer for PutRecord's input, ahead of the handler.
  Traces:   kinesis-cbor-error-encoding-and-serialization-exception#task#4 (expected_status 400, actual_status 200).

Cause 2 of 3: the record admitted by cause 1 is subsequently SERVED by GetRecords.
  AWS:      200 with an EMPTY Records list for that shard iterator — the PutRecord that would have produced the record was refused at the protocol layer, so no record exists. Recorded behavior only.
  Emulator: 200 with one Records entry whose Data is the coerced non-blob value, plus a SequenceNumber and ApproximateArrivalTimestamp minted for it.
  Why:      a reader observes a record AWS would never have stored; any consumer decoding Data as a blob reads a value that never passed blob encoding, and shard sequence numbering advances for a record that should not exist. This is a SEPARATE replayed step from cause 1 and must be re-replayed after the fix even though fixing cause 1 is expected to clear it — if the deserializer is fixed but already-admitted state is still served, this step keeps diverging.
  Fix:      follows from cause 1 in the request deserializer; the read path (GetRecords) and shard state need no behavior of their own beyond not holding records the deserializer must never have admitted.
  Traces:   kinesis-cbor-error-encoding-and-serialization-exception#task#8 ($.Records[0]: extra — expected no entry).

Cause 3 of 3: GetShardIterator with an integral number at the Timestamp member.
  AWS:      400, __type 'SerializationException', $.Message "class java.lang.Long can not be converted to a Timestamp" (recorded behavior only; the fixed text is "class " + " can not be converted to a Timestamp" and the interpolated part is the Java source type of the received wire value — java.lang.Long for an integral number). Smithy: GetShardIteratorInput$Timestamp targets a timestamp.
  Emulator: 200 with a normal GetShardIteratorOutput — no __type and no Message; the integer is coerced into a timestamp and an iterator is minted.
  Why:      a client that sends an epoch integer where the wire protocol demands a timestamp encoding gets a usable iterator from the emulator and a hard 400 from AWS, so AT_TIMESTAMP reads that work in the emulator fail in production.
  Fix:      the same shared request deserializer, for timestamp-targeted members.
  Traces:   kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#4 (expected_status 400, actual_status 200).

Note on existing issues: no open issue carries these replay keys. The open kinesis bundles about error wording (20261222T024941Z-kinesis-queue-arn-refusals-the-handler-owns-are-answered.md, 20261224T174121Z-kinesis-queue-arn-structural-refusals-still-answer-validationexception.md) concern handler-level InvalidArgumentException vs ValidationException on queue ARNs — a different layer, different operations and different keys; they do not cover a deserializer that does not refuse at all.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 134 fixtures, 1061 steps, 1040 passed, 21 mismatched, score 98.0%, bootstrap_signal false, emulator_up true. All three clusters below have verdict 'mismatch' with EMPTY stub_path and EMPTY owned_by (not already filed).

Cause 1 — fixture kinesis-cbor-error-encoding-and-serialization-exception, step task#4, divergence_key service=kinesis|PutRecord|status=400->200|keys=$.Message,$.__type,status:
  status:   expected 400, got 200
  $.__type: missing (expected 'SerializationException', got None)
  $.Message: missing (expected "'notbytes' can not be converted to a ByteBuffer", got None)
  Fixed vs variable: "' can not be converted to a ByteBuffer" is fixed text; 'notbytes' is the request's own Data value quoted by the deserializer and is NOT part of the requirement.

Cause 2 — fixture kinesis-cbor-error-encoding-and-serialization-exception, step task#8, divergence_key service=kinesis|GetRecords|status=200->200|keys=$.Records[0]:
  $.Records[0]: extra (expected None, got {'SequenceNumber': '491798205373219000000000000000000', 'ApproximateArrivalTimestamp': 1798205373.741, 'Data': 'notbytes', 'PartitionKey': 'pk-1'})
  The sequence number, arrival timestamp and partition key are this run's values; the requirement is only that no record exists for a PutRecord the deserializer must have refused.

Cause 3 — fixture kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record, step task#4, divergence_key service=kinesis|GetShardIterator|status=400->200|keys=$.Message,$.__type,status:
  status:   expected 400, got 200
  $.__type: missing (expected 'SerializationException', got None)
  $.Message: missing (expected 'class java.lang.Long can not be converted to a Timestamp', got None)
  Fixed vs variable: "class " and " can not be converted to a Timestamp" are fixed text; 'java.lang.Long' is the Java source type of the integral wire value received.

Model evidence: smithy_query query=operation operation=PutRecord,GetShardIterator, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json — PutRecordInput$Data target blob, required, @length min 0 max 10485760; GetShardIteratorInput$Timestamp target timestamp; SerializationException is in neither operation's modelled error set, consistent with it being a protocol/framing error raised before handler dispatch.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: call Kinesis PutRecord against an existing stream with the Data member carried on the wire as a text value instead of a blob/byte string (as fixture kinesis-cbor-error-encoding-and-serialization-exception does at task#4). Expect HTTP 400 with __type 'SerializationException' and Message "'<the sent value>' can not be converted to a ByteBuffer"; observe HTTP 200 and a normal PutRecordOutput.
3. Cause 2: continue that fixture — GetShardIterator + GetRecords on the stream (task#8). Expect Records to be empty; observe one record whose Data is the coerced value.
4. Cause 3: call GetShardIterator with ShardIteratorType AT_TIMESTAMP and the Timestamp member carried as a plain integral number (fixture kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record, task#4). Expect HTTP 400 with __type 'SerializationException' and Message 'class java.lang.Long can not be converted to a Timestamp'; observe HTTP 200 with a usable ShardIterator.
5. Re-replay all three steps after the fix: kinesis-cbor-error-encoding-and-serialization-exception#task#4 and #task#8, and kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#4. Confirm the remaining steps of both fixtures (the JSON-protocol AT_TIMESTAMP read that is expected to SUCCEED) still pass, so the deserializer is made strict about wire type without rejecting legitimately encoded timestamps.
