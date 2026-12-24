Issue-Source: trace-sweep-divergence
Issue-Trace: ebs-complete-snapshot-id-and-checksum-length-edges
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ebs-complete-snapshot-id-and-checksum-length-edges ebs-complete-snapshot-id-and-checksum-pattern-edges ebs-put-snapshot-block-id-and-checksum-pattern-edges
Issue-Shape-Id: com.amazonaws.ebs#Ebs
Issue-Key: ebs|CompleteSnapshot|2xx->4xx|$.Status
Issue-Key: ebs|CompleteSnapshot|2xx->4xx|status
Issue-Key: ebs|PutSnapshotBlock|4xx->4xx|$.Message
Issue-Key: ebs|PutSnapshotBlock|4xx->4xx|$.Reason
Issue-Key: ebs|PutSnapshotBlock|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: ebs|PutSnapshotBlock|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs
Issue-Commit: ab82895368450699864b313243502a1339d43f2d

# EBS direct API: CompleteSnapshot refuses a completion AWS accepts 202, and PutSnapshotBlock resolves the snapshot id before reading the block payload (2 causes)

> _Note: this issue was identified against the code base at commit `ab82895368450699864b313243502a1339d43f2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteSnapshot

## Description
Two net-new root causes on the EBS direct-API write path, both reached at the boundary values of SnapshotId/Checksum. Both are refusal-decision defects: the emulator refuses a request AWS accepts, and it answers a request AWS refuses with the wrong error class because it judges the request's parts in the wrong order.

Cause 1 of 2 — CompleteSnapshot refuses with 400 a completion AWS accepts with 202.

AWS: CompleteSnapshot is modelled `@http(method: POST, uri: "/snapshots/completion/{SnapshotId}", code: 202)` and its output shape CompleteSnapshotResponse carries a single member, `Status` (enum, @length 0..32) — Smithy: `smithy_query(query="operation", operation="CompleteSnapshot", model_path="services/service-com-amazonaws-ebs-ebs/smithy-model/com-amazonaws-ebs-ebs.json")`. The modelled 202 is the point: the call ACKNOWLEDGES that the sealing request has been taken, and reports the status the snapshot was in when it was accepted. The recorded response for a completion whose SnapshotId and Checksum sit at the edges of their modelled forms (SnapshotId @length 1..64 / @pattern `^snap-[0-9a-f]+$`; Checksum @length 0..64 / @pattern `^[A-Za-z0-9+/=]+$`) is HTTP 202 with body member `Status` = `pending` — i.e. a request whose members satisfy their modelled form is accepted, and whatever the declared aggregate turns out to describe is settled on the record afterwards, not as a precondition of the request. Beyond the 202/`Status` contract this is recorded behavior only.

Emulator: the same step answers HTTP 400 and the response carries no `Status` member at all (replay: `status: expected 202, got 400` / `$.Status: missing (expected 'pending', got None)`). The handler treats the declared aggregate Checksum as a precondition of the REQUEST rather than of the finalised status: `services/service-com-amazonaws-ebs-ebs/src/ops/complete_snapshot.rs` recomputes the snapshot's linear aggregate and, on any disagreement, returns `validation("INVALID_PARAMETER_VALUE", checksum_mismatch_message(..))` (lines 243-260) instead of accepting the completion and letting the record finalise. Hypothesis: that synchronous aggregate comparison (or the sibling form walk `header_constraint_refusal`, lines 210-212, at the exact boundary lengths/patterns these fixtures exercise) is what converts an accepted completion into a refusal; the replay asserts only the status and the `Status` member, so the refusal's own Message/Reason are not pinned by the recording.

Why: a client that seals a snapshot through the direct API gets a 400 where AWS gives it 202 + `Status`. The whole upload is lost at the last step — nothing in the SDK retries a ValidationException — so a correct producer that wrote every block and computed its aggregate exactly as documented cannot finish a snapshot at all, and the snapshot is left unsealed in `pending` instead of transitioning on its own.

Fix: CompleteSnapshot's handler/refusal decision in the ebs service crate — the accept-vs-refuse split, not the serializer. The modelled-form walk must admit values at their boundaries, and a declared aggregate that does not describe the stored content must decide the FINALISED status (the record going to `error`) rather than refuse the request, so the response is the modelled 202 carrying the accepted status.

Traces: ebs-complete-snapshot-id-and-checksum-length-edges#task#6 (representative), ebs-complete-snapshot-id-and-checksum-pattern-edges#task#6 — same cluster, both expect 202/`Status: pending`.

Cause 2 of 2 — PutSnapshotBlock resolves the snapshot id before it reads the block payload, so an unreadable body is reported as a missing snapshot.

AWS: PutSnapshotBlock is modelled `@http(method: PUT, uri: "/snapshots/{SnapshotId}/blocks/{BlockIndex}", code: 201)` with `BlockData` bound `@httpPayload` + `@streaming` and `DataLength`, `Checksum`, `ChecksumAlgorithm` all `@required`; its modelled errors include ValidationException (httpError 400, members `Message` + `Reason` from ValidationExceptionReason) and ResourceNotFoundException (httpError 404) — same smithy_query as above. The recorded response for this request is HTTP 400 with `Reason` = `INVALID_PARAMETER_VALUE` and `Message` = `Failed to read block data`, and a ValidationException error type on `x-amzn-errortype`. That message is wholly fixed text for this error class — it names no request value — and the recording shows AWS judging whether the declared payload can be read BEFORE it resolves the snapshot id: the id in this step names a snapshot that does not exist, and AWS still answers 400 "Failed to read block data", not 404.

Emulator: the same step answers HTTP 404 with `Reason` = `SNAPSHOT_NOT_FOUND`, `Message` = "The snapshot '<snapshotId>' does not exist." and `x-amzn-errortype: ResourceNotFoundException` (replay: `status: expected 400, got 404`; `$.Reason: value_mismatch (expected 'INVALID_PARAMETER_VALUE', got 'SNAPSHOT_NOT_FOUND')`; `$.Message: value_mismatch (expected 'Failed to read block data', got "The snapshot 'snap-...' does not exist.")`). In that actual message the sentence frame `The snapshot '<id>' does not exist.` is the emulator's fixed text and the quoted id is the request's SnapshotId; the recorded AWS message for this class has no variable part at all.

Why: a producer that sends a malformed or truncated block body is told the snapshot is missing. It is the wrong error class (404 ResourceNotFoundException vs 400 ValidationException), the wrong Reason and the wrong message, so a client retries against a different snapshot id or re-runs StartSnapshot instead of re-sending the block — and any code branching on ValidationExceptionReason == INVALID_PARAMETER_VALUE never sees it.

Fix: PutSnapshotBlock's handler ordering/validation in the ebs service crate — the readability check on the `@httpPayload` BlockData (against the declared DataLength/Checksum) must run before the snapshot id is resolved through the shared snapshot-resolution rule, and must be reported as the modelled ValidationException with Reason INVALID_PARAMETER_VALUE and the fixed message "Failed to read block data". Related but NOT covering this: open issue 20261215T134032Z-ebs-putsnapshotblock-error-response--r2.md concerns the Checksum-before-Progress ordering WITHIN the constraint walk, not payload-readability vs snapshot resolution.

Traces: ebs-put-snapshot-block-id-and-checksum-pattern-edges#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 95 steps, 90 passed, 5 mismatched).

Cause 1 — fixture ebs-complete-snapshot-id-and-checksum-length-edges, step task#6, operation CompleteSnapshot, service ebs, verdict mismatch:
  expected_status 202, actual_status 400
  detail: "status: expected 202, got 400" / "$.Status: missing (expected 'pending', got None)"
  affected (same cluster): ebs-complete-snapshot-id-and-checksum-length-edges#task#6, ebs-complete-snapshot-id-and-checksum-pattern-edges#task#6
  divergence_key: service=ebs|CompleteSnapshot|status=202->400|keys=$.Status,status
  Expected (AWS): 202 Accepted, body {"Status": "pending"}
  Actual (emulator): 400, no Status member
  Model: CompleteSnapshot @http code 202; output CompleteSnapshotResponse$Status (enum, @length 0..32)

Cause 2 — fixture ebs-put-snapshot-block-id-and-checksum-pattern-edges, step task#1, operation PutSnapshotBlock, service ebs, verdict mismatch:
  expected_status 400, actual_status 404
  detail: "status: expected 400, got 404" / "$.Message: value_mismatch (expected 'Failed to read block data', got \"The snapshot 'snap-03b4c5d6e7f8a9b0c' does not exist.\")" / "$.Reason: value_mismatch (expected 'INVALID_PARAMETER_VALUE', got 'SNAPSHOT_NOT_FOUND')" / "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')"
  divergence_key: service=ebs|PutSnapshotBlock|status=400->404|keys=$.Message,$.Reason,$headers.x-amzn-errortype,status
  Expected (AWS): 400 ValidationException, Reason=INVALID_PARAMETER_VALUE, Message="Failed to read block data" (fixed text, no variable parts)
  Actual (emulator): 404 ResourceNotFoundException, Reason=SNAPSHOT_NOT_FOUND, Message="The snapshot '<SnapshotId from the request>' does not exist."
  Model: PutSnapshotBlock errors include ValidationException (400) and ResourceNotFoundException (404); BlockData is @httpPayload @streaming @required

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout.
2. Replay the wire corpus simparity-wire-aws-v1 against it.
3. Cause 1: replay fixture ebs-complete-snapshot-id-and-checksum-length-edges and drive it to step task#6 — a CompleteSnapshot whose SnapshotId and Checksum sit at the boundaries of their modelled @length/@pattern. Observe HTTP 400 with no Status member instead of the recorded 202 + {"Status":"pending"}. The twin fixture ebs-complete-snapshot-id-and-checksum-pattern-edges#task#6 reproduces it identically.
4. Cause 2: replay fixture ebs-put-snapshot-block-id-and-checksum-pattern-edges step task#1 — a PutSnapshotBlock whose declared block payload cannot be read, addressed at a snapshot id that resolves to nothing. Observe 404 ResourceNotFoundException / SNAPSHOT_NOT_FOUND / "The snapshot '...' does not exist." instead of 400 ValidationException / INVALID_PARAMETER_VALUE / "Failed to read block data".
