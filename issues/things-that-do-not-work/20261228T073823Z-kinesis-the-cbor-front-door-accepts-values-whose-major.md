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
Issue-Key: kinesis|GetShardIterator|4xx->2xx|$.Message
Issue-Key: kinesis|GetShardIterator|4xx->2xx|$.__type
Issue-Key: kinesis|GetShardIterator|4xx->2xx|status
Issue-Key: kinesis|GetRecords|2xx->2xx|$.Records[*]
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: b0bd77254126c901139d5fcc82f2420997402a78

# The CBOR front door accepts values whose major type contradicts the modelled shape instead of raising SerializationException

> _Note: this issue was identified against the code base at commit `b0bd77254126c901139d5fcc82f2420997402a78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
This issue bundles 3 net-new root causes that share ONE fault: on the CBOR wire encoding, the emulator binds a request member whose encoded type does not match the modelled shape instead of refusing the request at the protocol layer, so a request AWS answers 400 SerializationException is answered 200 - and, for PutRecord, the malformed value is admitted into stream state and later read back.

Shared model evidence (smithy_query query=operation operation=PutRecord,GetShardIterator, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): PutRecord.Data is required with target Data, type blob, @length 0..10485760; GetShardIterator.Timestamp has target Timestamp, type timestamp. SerializationException appears in NEITHER operation's modelled error list (PutRecord: AccessDenied, DryRunOperation, InternalFailure, InvalidArgument, the KMS family, ProvisionedThroughputExceeded, ResourceNotFound; GetShardIterator: AccessDenied, DryRunOperation, InternalFailure, InvalidArgument, ProvisionedThroughputExceeded, ResourceNotFound) because it is raised by the protocol/deserialization layer ahead of the handler, not modelled on the operation. Its status, __type and message below are taken from the recorded responses: recorded behavior only.

The requirement shared by causes 1 and 2: when a CBOR-encoded member cannot be converted to the modelled shape, the front door answers HTTP 400 with body __type 'SerializationException' and a Message naming the value or its type and the target type, and the handler never runs - no state changes and no success body.

Cause 1 of 3: PutRecord over CBOR with Data encoded as a text string rather than a byte string.
  AWS:      400, __type 'SerializationException', Message "'<value>' can not be converted to a ByteBuffer" - fixed text is the single-quoted value followed by " can not be converted to a ByteBuffer"; the variable part is the offending value as it appeared in the request (the recording's 'notbytes' is that request's value, not a constant). No record is appended to the stream. (Smithy: PutRecord.Data required, target Data, blob, @length 0..10485760; SerializationException is not modelled on the operation - protocol layer. Message text recorded behavior only.)
  Emulator: 200 with a PutRecord success body (ShardId/SequenceNumber) and no __type/Message at all, and the text value is stored as the record's Data.
  Why:      a client is told its write succeeded for a payload the real service refuses, so the failure surfaces later and elsewhere - a producer that would have re-encoded its blob on the 400 instead publishes a record real Kinesis never accepts, and the stream now holds data no consumer contract covers.
  Fix:      the CBOR request deserializer's blob handling for this service's front door - a member targeting a blob must be refused with the SerializationException template when the encoded item is not a byte string, before dispatch to PutRecord's handler.
  Traces:   kinesis-cbor-error-encoding-and-serialization-exception#task#4.

Cause 2 of 3: GetShardIterator over CBOR with Timestamp encoded as a plain integer rather than a timestamp item.
  AWS:      400, __type 'SerializationException', Message "class <java type> can not be converted to a Timestamp" - fixed text is "class " plus " can not be converted to a Timestamp"; the variable part is the deserializer's name for the supplied value's type (the recording shows java.lang.Long for an integer). The same fixture records that the JSON encoding DOES accept an epoch number at Timestamp and reads the record, so the refusal is specific to CBOR, where an integer is not a timestamp item. (Smithy: GetShardIterator.Timestamp target Timestamp, type timestamp; SerializationException not modelled - protocol layer. Message text recorded behavior only.)
  Emulator: 200 with a ShardIterator in the body and no __type/Message.
  Why:      the client receives an iterator derived from an unspecified interpretation of the integer instead of the refusal that tells it its encoder is wrong, so AT_TIMESTAMP reads silently start from the wrong position rather than failing fast.
  Fix:      the CBOR request deserializer's timestamp handling on the same front door; it must not coerce an integer item into the modelled timestamp.
  Traces:   kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#4.

Cause 3 of 3: the record admitted by cause 1 is subsequently served by GetRecords.
  AWS:      200 with Records empty - the PutRecord that carried the wrongly-typed Data was refused, so the shard holds nothing to return for that iterator. (Smithy: GetRecords output Records; recorded behavior only for the emptiness, which follows from the refusal in cause 1.)
  Emulator: 200 with one element in Records whose Data is the text value the refused PutRecord carried. The element's SequenceNumber and ApproximateArrivalTimestamp are per-run values and are not part of the requirement; what diverges is that the element exists at all.
  Why:      a consumer reads a record that does not exist in AWS, so any test or pipeline that asserts a malformed write was rejected sees it delivered - the divergence has escaped the request that caused it and now lives in replayable stream state.
  Fix:      state: the shard must not contain the record; it follows from cause 1 refusing before the handler appends, and this step is the assertion that the refusal is enforced at the state layer rather than only in the response.
  Traces:   kinesis-cbor-error-encoding-and-serialization-exception#task#8.

Note on existing issues. 20261022T141000Z-vendor-cbor-serializer-reemits-member-key-in-a-list-of-scalars.md concerns CBOR SERIALIZATION of responses and carries none of these replay keys; no open issue covers CBOR request deserialization for kinesis. 20261227T131653Z-connectcampaignsv2-untagresource-wrong-behavior.md discusses SerializationException typing for a different service's front door.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 1033 passed, 28 mismatched, score 97.4%, bootstrap_signal false, emulator_up true, divergence_count 17). All three clusters: verdict mismatch, stub_path EMPTY, owned_by EMPTY.

Cause 1 - fixture kinesis-cbor-error-encoding-and-serialization-exception, step task#4, divergence_key service=kinesis|PutRecord|status=400->200|keys=$.Message,$.__type,status, affected_count 1:
  status   expected 400, got 200
  $.__type expected 'SerializationException', got None (absent)
  $.Message expected "'notbytes' can not be converted to a ByteBuffer", got None (absent)
  Fixed vs variable: "'" + <the request's Data value> + "' can not be converted to a ByteBuffer"; 'notbytes' is this recording's request value.

Cause 2 - fixture kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record, step task#4, divergence_key service=kinesis|GetShardIterator|status=400->200|keys=$.Message,$.__type,status, affected_count 1:
  status   expected 400, got 200
  $.__type expected 'SerializationException', got None
  $.Message expected 'class java.lang.Long can not be converted to a Timestamp', got None
  Fixed vs variable: "class " + <type name of the supplied value> + " can not be converted to a Timestamp".

Cause 3 - fixture kinesis-cbor-error-encoding-and-serialization-exception, step task#8, divergence_key service=kinesis|GetRecords|status=200->200|keys=$.Records[0], affected_count 1:
  $.Records[0] expected None (no such record), got {'SequenceNumber': '491798443128086000000000000000000', 'ApproximateArrivalTimestamp': 1798443128.605, 'Data': 'notbytes', 'PartitionKey': 'pk-1'} - the sequence number and arrival timestamp are per-run values; the divergence is the presence of the element.

Model evidence: smithy_query query=operation operation=PutRecord,GetShardIterator, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json - PutRecord.Data required, target Data (blob, @length 0..10485760); GetShardIterator.Timestamp target Timestamp (timestamp); SerializationException is absent from both operations' modelled error lists, confirming it is a protocol-layer refusal.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: create a stream, then send a CBOR-encoded PutRecord (Content-Type application/x-amz-cbor-1.1, target Kinesis_20131202.PutRecord) whose Data member is encoded as a text string instead of a byte string. Expect HTTP 400 with __type 'SerializationException' and Message "'<that value>' can not be converted to a ByteBuffer"; observe HTTP 200 with a ShardId/SequenceNumber body. Equivalently replay fixture kinesis-cbor-error-encoding-and-serialization-exception step task#4.
3. Cause 3: from the same fixture, obtain a TRIM_HORIZON iterator on that shard and call GetRecords. Expect Records to be empty; observe one record whose Data is the text value from step 2. Equivalently replay fixture kinesis-cbor-error-encoding-and-serialization-exception step task#8.
4. Cause 2: send a CBOR-encoded GetShardIterator with ShardIteratorType AT_TIMESTAMP and Timestamp encoded as a plain integer. Expect HTTP 400, __type 'SerializationException', Message "class <type> can not be converted to a Timestamp"; observe HTTP 200 with a ShardIterator. Equivalently replay fixture kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record step task#4.
5. Regression guard: the same fixture's JSON path must keep working - an AT_TIMESTAMP GetShardIterator sent as AWS-JSON with an epoch NUMBER at Timestamp is accepted and reads the record, so the type check belongs to the CBOR deserializer and must not be applied to the JSON encoding.
