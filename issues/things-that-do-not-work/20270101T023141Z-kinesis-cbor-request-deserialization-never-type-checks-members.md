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
Issue-Commit: 05d7cf5ef04d469b3171916e466860fd0658a610

# kinesis CBOR request deserialization never type-checks members, so a mistyped Data or Timestamp is accepted instead of SerializationException (3 causes)

> _Note: this issue was identified against the code base at commit `05d7cf5ef04d469b3171916e466860fd0658a610`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
The emulator's Kinesis request deserializer does not enforce a member's modelled wire TYPE when the request arrives on the CBOR variant of the Kinesis wire (Content-Type application/x-amz-cbor-1.1, the x-amz-cbor encoding of the modelled awsJson1_1 protocol). A member whose supplied value has a wire type that cannot be converted to the modelled target is taken at face value rather than refused, so the request succeeds with 200, the mistyped value is written into stream state, and a subsequent read serves it back. AWS refuses the request before any handler runs, with HTTP 400 and the framework-level error SerializationException.

This is ONE deserializer defect with THREE separately-recorded causes; all three must be closed.

Cause 1 of 3 - PutRecord accepts a non-blob value for the blob member Data.
AWS: Smithy: PutRecordInput$Data is @required with target Data, type=blob (length 0..10485760); service Kinesis_20131202, protocol awsJson1_1 served in its x-amz-cbor-1.1 variant. A blob member on that wire must arrive as a byte string; a text/string value is not coerced to bytes. Recorded behavior: HTTP 400 with __type 'SerializationException' and Message "'<value>' can not be converted to a ByteBuffer". Fixed text of that message is " can not be converted to a ByteBuffer"; the single-quoted leading part is the offending value exactly as the request supplied it for Data (in the fixture, 'notbytes'). Note the member name is 'Message' (capital M) in this error shape, not 'message'.
Emulator: answers HTTP 200 with a normal PutRecordOutput (ShardId/SequenceNumber) and no __type or Message member at all - the mistyped value is accepted and a record is created.
Why: a client that sends a wrongly-typed blob (a common SDK/marshaller bug, and exactly what a conformance or negative test asserts) gets a success and a sequence number from the emulator where AWS gives it a 400 SerializationException. The mistake is silently absorbed instead of surfaced, and the stream is left holding a record AWS would never have stored.
Fix: the Kinesis CBOR/JSON request deserializer shared by the data-plane operations - the blob-member decode path - must reject a non-byte-string value with the framework SerializationException (400) before PutRecord's handler is entered, rather than PutRecord's own validation.
Traces: kinesis-cbor-error-encoding-and-serialization-exception#task#4 (PutRecord, expected 400/SerializationException, got 200).

Cause 2 of 3 - the record admitted by cause 1 is then served by GetRecords.
AWS: because the PutRecord of cause 1 is refused at 400, no record is ever appended, so a GetRecords over that shard returns Records as an empty list (Smithy: GetRecordsOutput$Records is @required, target RecordList).
Emulator: returns an extra Records[0] carrying the mistyped value as Data together with a generated SequenceNumber, ApproximateArrivalTimestamp and the request's PartitionKey. The extra element is the divergence; the generated id and timestamp values themselves are per-run and not part of the requirement.
Why: the state consequence of cause 1 is observable to every later consumer of the shard. A client replaying or validating stream contents sees a record AWS does not have, so record counts, sequence-number progression and any checksum over the shard diverge for the rest of the stream's life - the fix for cause 1 must also leave no such record behind.
Fix: follows from cause 1 (reject in the deserializer so the record is never appended by the PutRecord handler's state write); verify on the GetRecords read path that nothing was stored.
Traces: kinesis-cbor-error-encoding-and-serialization-exception#task#8 (GetRecords, $.Records[0] extra).

Cause 3 of 3 - GetShardIterator accepts an integer for the timestamp member Timestamp.
AWS: Smithy: GetShardIteratorInput$Timestamp has target Timestamp, type=timestamp (used with ShardIteratorType AT_TIMESTAMP). On the CBOR variant a timestamp member must arrive as a timestamp value, not a bare integer; the integer is not coerced to an epoch time. Recorded behavior: HTTP 400 with __type 'SerializationException' and Message 'class java.lang.Long can not be converted to a Timestamp'. Fixed text is 'class <java-type> can not be converted to a Timestamp'; the variable part is the name of the wire type actually supplied (java.lang.Long for an integer). The fixture's own name records that the JSON wire accepts the same integer and goes on to read the record - so the requirement is specific to the CBOR wire, where this value is not a timestamp.
Emulator: answers HTTP 200 with a GetShardIteratorOutput carrying a ShardIterator, with no __type or Message member - the integer is silently treated as an epoch time.
Why: a client whose marshaller emits a plain integer for AT_TIMESTAMP is told by AWS that its request is unserializable, but is told by the emulator that it has a valid iterator; it then reads from a position AWS would never have resolved, so the emulator validates a client that cannot work against the real service.
Fix: the same Kinesis CBOR request deserializer - the timestamp-member decode path - must raise the framework SerializationException (400) for a non-timestamp wire value, keeping the JSON path's existing coercion behavior intact.
Traces: kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#4 (GetShardIterator, expected 400/SerializationException, got 200).

No open issue owns these: the replay marked all three clusters with an empty owned_by, and the existing CBOR issues (20261022T141000Z-vendor-cbor-serializer-reemits-member-key-in-a-list-of-scalars.md, 20261230T081447Z-acm-pca-customattributes-only-subject-refused-as-unencodable.md) concern the serializer's output and acm-pca respectively, not Kinesis request-side type checking.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 1065/1093 steps passed).

Cause 1 - fixture kinesis-cbor-error-encoding-and-serialization-exception, step task#4, operation PutRecord:
  expected status 400, actual status 200
  $.__type: missing (expected 'SerializationException', got None)
  $.Message: missing (expected "'notbytes' can not be converted to a ByteBuffer", got None)

Cause 2 - fixture kinesis-cbor-error-encoding-and-serialization-exception, step task#8, operation GetRecords:
  expected status 200, actual status 200
  $.Records[0]: extra (expected None, got {'SequenceNumber': '491798770503956000000000000000000', 'ApproximateArrivalTimestamp': 1798770504.478, 'Data': 'notbytes', 'PartitionKey': 'pk-1'})
  (the sequence number and timestamp shown are per-run values; the requirement is that Records is empty)

Cause 3 - fixture kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record, step task#4, operation GetShardIterator:
  expected status 400, actual status 200
  $.__type: missing (expected 'SerializationException', got None)
  $.Message: missing (expected 'class java.lang.Long can not be converted to a Timestamp', got None)

Model grounding (smithy_query on services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json):
  service_info: sdkId Kinesis, version 2013-12-02, protocols ['awsJson1_1'] with http ['http/1.1','h2']
  PutRecord input: Data -> target Data, required true, type blob, length 0..10485760
  GetShardIterator input: Timestamp -> target Timestamp, type timestamp
  GetRecords output: Records -> target RecordList, required true

## Steps to Reproduce
1. git clone the repo and boot the emulator from that checkout.
2. Replay fixture kinesis-cbor-error-encoding-and-serialization-exception:
   a. step task#4 - send PutRecord on the CBOR wire (Content-Type application/x-amz-cbor-1.1, X-Amz-Target Kinesis_20131202.PutRecord) to the created stream with Data supplied as a text string ('notbytes') rather than a byte string, and PartitionKey 'pk-1'. Expect HTTP 400 with __type 'SerializationException' and Message "'notbytes' can not be converted to a ByteBuffer"; the emulator answers HTTP 200 with a ShardId and SequenceNumber.
   b. step task#8 - GetShardIterator + GetRecords over the same shard. Expect Records to be empty; the emulator returns one record whose Data is the mistyped 'notbytes' value.
3. Replay fixture kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record, step task#4 - send GetShardIterator on the CBOR wire with ShardIteratorType AT_TIMESTAMP and Timestamp supplied as a bare integer. Expect HTTP 400 with __type 'SerializationException' and Message 'class java.lang.Long can not be converted to a Timestamp'; the emulator answers HTTP 200 with a ShardIterator.
4. Re-replay both fixtures after the fix; every step of each must pass.
