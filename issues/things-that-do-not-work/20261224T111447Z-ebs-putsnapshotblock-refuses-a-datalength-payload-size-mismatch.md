Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ebs.put-snapshot-block-datalength-mismatch-rejected
Issue-Shape-Id: com.amazonaws.ebs#Ebs
Issue-Key: ebs.put-snapshot-block-datalength-mismatch-rejected|run#7|AssertionError|assert msg == f"Block data length 1000 is not valid, expected {_BLOCK_SIZE}", f"got msg={msg!r}"
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs
Issue-Commit: 8e2d8e30b540b02247b46c706613b151a1563434

# ebs PutSnapshotBlock refuses a DataLength/payload-size mismatch with 'Failed to read block data' instead of AWS's 'Block data length <N> is not valid, expected 524288'

> _Note: this issue was identified against the code base at commit `8e2d8e30b540b02247b46c706613b151a1563434`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSnapshotBlock

## Description
One cause (Cause 1 of 1).

Cause 1 of 1: PutSnapshotBlock's refusal precedence puts the "payload could not be read" sentence ahead of the DataLength value check, so a request that declares an unsupported DataLength is reported with the wrong message.

AWS: Smithy (services/service-com-amazonaws-ebs-ebs/smithy-model/com-amazonaws-ebs-ebs.json) models PutSnapshotBlockRequest$DataLength as a required @httpHeader("x-amz-Data-Length") integer and documents it as "The size of the data to write to the block, in bytes. Currently, the only supported size is 524288 bytes. Valid values: 524288"; the operation models ValidationException (HTTP 400) for input that "fails to satisfy the constraints of the EBS direct APIs". For a DataLength that is not 524288, AWS answers HTTP 400 ValidationException whose Message is "Block data length <DataLength> is not valid, expected 524288" — fixed text "Block data length " / " is not valid, expected ", with the first variable part taken from the request's DataLength header and the second being the service's one supported block size (524288). This is the behaviour the recorded check asserts, and it holds whatever number of bytes the body actually carried, because an unsupported declared length is rejected on its own value.

Emulator: for the same request (DataLength=1000, a 524288-byte body, a matching SHA256 checksum, a pending snapshot) the emulator answers HTTP 400 ValidationException with Message "Failed to read block data" (Reason INVALID_PARAMETER_VALUE). The status and error code are right; the message is a different sentence entirely and names neither the rejected length nor the expected one. The handler reaches the payload-vs-declared-length comparison (which emits the fixed sentence FAILED_TO_READ_BLOCK_DATA_MESSAGE) before it ever evaluates whether DataLength is a supported value at all, so for any DataLength != 524288 the "unsupported length" message is unreachable unless the caller also sends exactly that many body bytes.

Why: a client that keys retry/repair logic on the message — or a human reading it — is told the service could not read the block payload, when in fact the payload arrived intact and the request's declared DataLength is the only thing wrong. The message AWS returns tells the caller exactly which length it sent and which length is supported, so the fix is obvious; the emulator's message points at the body instead and sends the caller looking for a transport or signing problem. Tests and tooling that assert on AWS's documented sentence fail against the emulator even though the status and code match.

Fix: the refusal ordering and message selection in this operation's handler — the DataLength value check (is it the one supported block size?) must be judged on the request's own header value before the payload-length comparison that produces the failed-read sentence, so the unsupported-length message is what a DataLength != 524288 earns regardless of the body's size. The failed-read sentence should remain only for a body whose byte count diverges from a DataLength that IS supported.

Traces: ebs.put-snapshot-block-datalength-mismatch-rejected — asserts code == "ValidationException" (passes) then Message == "Block data length 1000 is not valid, expected 524288" and gets 'Failed to read block data'. Code citations: services/service-com-amazonaws-ebs-ebs/src/ops/put_snapshot_block.rs:270-276 (the failed-read refusal, emitted first) vs :319-324 (the unsupported-DataLength refusal, reached only after the state lookup and only when the body length matched).

## Evidence
Check ebs.put-snapshot-block-datalength-mismatch-rejected, replayed against the emulator:

Request: StartSnapshot(VolumeSize=1) -> snap-...; then PUT /snapshots/{SnapshotId}/blocks/0 with a 524288-byte body, x-amz-Data-Length: 1000, x-amz-Checksum: <base64 SHA256 of the body>, x-amz-Checksum-Algorithm: SHA256.

Expected (AWS): HTTP 400, Error.Code = "ValidationException", Error.Message = "Block data length 1000 is not valid, expected 524288" (fixed text "Block data length " + <the request's DataLength> + " is not valid, expected " + 524288, the one block size the model documents as valid).

Actual (emulator): HTTP 400, Error.Code = "ValidationException" (matches), Error.Message = "Failed to read block data".

Assertion from the suite:
  assert msg == f"Block data length 1000 is not valid, expected {_BLOCK_SIZE}", f"got msg={msg!r}"
  AssertionError: got msg='Failed to read block data'

Source of the divergence — services/service-com-amazonaws-ebs-ebs/src/ops/put_snapshot_block.rs:270-276 compares the arrived payload length against input.data_length and returns validation("INVALID_PARAMETER_VALUE", FAILED_TO_READ_BLOCK_DATA_MESSAGE) at that point, while the check that DataLength is the supported 524288 (invalid_block_data_length_message, :319-324) runs only afterwards, behind the state lock. Smithy: PutSnapshotBlockRequest$DataLength is @required, @httpHeader "x-amz-Data-Length"; documented "Currently, the only supported size is 524288 bytes. Valid values: 524288"; modelled error ValidationException httpError 400.

Note: the emulator's positive control in the same check passes (a correctly sized block at index 1 is stored, completed and listed), so only the refusal message diverges.

## Steps to Reproduce
1. Call StartSnapshot(VolumeSize=1) against the emulator's ebs endpoint and note the returned SnapshotId.
2. Build a 524288-byte random payload and its base64-encoded SHA256 digest.
3. Call PutSnapshotBlock(SnapshotId=<id>, BlockIndex=0, BlockData=<the 524288-byte payload>, DataLength=1000, Checksum=<the digest>, ChecksumAlgorithm="SHA256") — i.e. PUT /snapshots/{SnapshotId}/blocks/0 with x-amz-Data-Length: 1000 and the payload's true checksum.
4. Read the error response: it is HTTP 400 ValidationException with Message 'Failed to read block data'. AWS answers HTTP 400 ValidationException with Message 'Block data length 1000 is not valid, expected 524288'.
5. Repeat with DataLength set to any other unsupported value (e.g. 262144) and a body of that same size: the emulator then reaches its own unsupported-length sentence, confirming the unsupported-DataLength message is only reachable when the body size happens to equal the declared length.
