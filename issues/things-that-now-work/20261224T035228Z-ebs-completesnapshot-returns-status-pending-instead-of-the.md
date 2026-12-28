Issue-Source: trace-sweep-divergence
Issue-Trace: ebs-snapshot-lifecycle-and-block-listing
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ebs-snapshot-lifecycle-and-block-listing
Issue-Shape-Id: com.amazonaws.ebs#Ebs
Issue-Key: ebs|CompleteSnapshot|2xx->2xx|$.Status
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs
Issue-Commit: 8818c36c7c7ca3c25bd0ffe728772382d4e2ac29

# ebs CompleteSnapshot returns Status 'pending' instead of the completed status the seal finalises

> _Note: this issue was identified against the code base at commit `8818c36c7c7ca3c25bd0ffe728772382d4e2ac29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteSnapshot

## Description
Cause 1 of 1: ebs CompleteSnapshot's 202 Accepted body reports Status 'pending' for a snapshot whose declared ChangedBlocksCount and aggregate Checksum match the blocks written, where AWS reports 'completed'.

AWS: Smithy (services/service-com-amazonaws-ebs-ebs/smithy-model/com-amazonaws-ebs-ebs.json) — CompleteSnapshot is POST /snapshots/completion/{SnapshotId} with @http(code: 202); its output shape CompleteSnapshotResponse has a single member Status targeting com.amazonaws.ebs#Status, an enum whose values are exactly completed | pending | error, documented as "The status of the snapshot." The operation's own documentation states: "Seals and completes the snapshot after all of the required blocks of data have been written to it. Completing the snapshot changes the status to completed." The recorded response for a successful seal confirms it: HTTP 202 with body {"Status": "completed"}. So the acknowledgement carries the status the seal put the record in — 'completed' when the caller's account of the content (ChangedBlocksCount, and the aggregate Checksum when supplied) agrees with the blocks actually written; 'error' is the modelled value for a snapshot whose completion was accepted but whose account did not agree. 'pending' is the status of a snapshot that is still open for writes, i.e. before CompleteSnapshot is called, which is why StartSnapshot reports it.

Emulator: the handler accepts the completion, applies it to the stored record (Snapshot::apply_completion), and then unconditionally serialises Status = pending regardless of what the seal finalised the record to. Replay observed HTTP 202 (status matches) with $.Status = 'pending' where 'completed' was recorded — a value_mismatch on the response's only member.

Why: a client that polls CompleteSnapshot's own answer, or that drives a write-then-seal loop and branches on the returned Status, never sees the snapshot reach a terminal state from this call. It reads back 'pending' and either keeps waiting, retries the seal, or — worse — cannot distinguish a snapshot that completed cleanly from one that finalised to 'error', because both come back as 'pending'. Since Status is the entire body of this response, the operation effectively carries no information about the outcome it just performed, so the AWS-documented contract "completing the snapshot changes the status to completed" is unobservable through the only channel the API offers for it.

Fix: the CompleteSnapshot handler's response construction. It must report the status the stored snapshot actually holds after the completion is applied (the SnapshotStatus the record finalised to, mapped through its wire form) rather than a constant. The code comment that justifies the constant — reading @http(code: 202) "Accepted" as meaning the sealing is still outstanding — is the mistaken premise: 202 is this operation's modelled success code for every outcome, including the completed one the recording shows, and does not make the body's Status 'pending'. Both the already-completed branch (a second seal of the same snapshot) and the accepted-but-errored branch must likewise report the record's own status, not 'pending'. Message rule: no error message is involved; the requirement is the response member's value — the fixed enum token from com.amazonaws.ebs#Status chosen by the record's state ('completed' for a snapshot whose declared count and aggregate describe the blocks written, 'error' for one whose accepted completion did not). No value from any single recording (snapshot id, block count, checksum) is part of the requirement.

Traces: ebs-snapshot-lifecycle-and-block-listing#task#5 (the only affected step in the cluster).</description>

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 95 steps, 92 passed).

Divergence cluster divergence_key="service=ebs|CompleteSnapshot|status=202->202|keys=$.Status", verdict=mismatch, service=ebs, operation=CompleteSnapshot.
Fixture: ebs-snapshot-lifecycle-and-block-listing, step_key: task#5.
Expected status 202, actual status 202 (status matches).
Body detail: "$.Status: value_mismatch (expected 'completed', got 'pending')".
affected_count=1, affected=["ebs-snapshot-lifecycle-and-block-listing#task#5"].
No stub_path (operation is implemented) and no owned_by (no open issue carries this replay key).

Source confirmation: services/service-com-amazonaws-ebs-ebs/src/ops/complete_snapshot.rs, the tail of `handle` — after applying the completion to the stored snapshot it returns `CompleteSnapshotOutput { status: Some(SnapshotStatus::Pending.as_wire().to_string()) }`, a constant that ignores the record's finalised status. The preceding comment states the intent explicitly ("the answer reports the snapshot with the sealing this request asks for still outstanding ... `pending`").

Model evidence: smithy_query(query="operation", operation="CompleteSnapshot") shows output { Status: target Status, enum } and http { method POST, uri /snapshots/completion/{SnapshotId}, code 202 }; smithy_query(query="shape", shape="Status") shows values ["completed", "pending", "error"]; the operation doc in the model states "Completing the snapshot changes the status to completed."

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture ebs-snapshot-lifecycle-and-block-listing from trace set simparity-wire-aws-v1 and let it run to step task#5.
   Equivalently by hand against the ebs endpoint:
   a. StartSnapshot (POST /snapshots) with a VolumeSize, and note the returned SnapshotId (Status comes back 'pending', correctly).
   b. PutSnapshotBlock (PUT /snapshots/{SnapshotId}/blocks/{BlockIndex}) for each block, each with its x-amz-Checksum and x-amz-Checksum-Algorithm: SHA256.
   c. CompleteSnapshot: POST /snapshots/completion/{SnapshotId} with x-amz-ChangedBlocksCount set to the number of blocks written in (b), and x-amz-Checksum / x-amz-Checksum-Algorithm: SHA256 / x-amz-Checksum-Aggregation-Method: LINEAR carrying the correct linear aggregate of those block checksums.
3. Observe the response: HTTP 202 with body {"Status": "pending"}.
4. Expected (AWS, and the recorded response): HTTP 202 with body {"Status": "completed"} — the status the seal put the snapshot in.
5. Cross-check that the record itself did complete: a subsequent ListSnapshotBlocks / ec2 DescribeSnapshots read of the same snapshot resolves it as completed, so only the CompleteSnapshot acknowledgement reports the wrong value.
