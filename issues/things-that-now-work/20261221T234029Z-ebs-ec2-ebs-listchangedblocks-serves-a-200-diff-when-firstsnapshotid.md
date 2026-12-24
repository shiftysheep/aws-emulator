Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ebs__ec2.list-changed-blocks-from-an-empty-ec2-volume-snapshot-rejected
Issue-Key: ebs__ec2.list-changed-blocks-from-an-empty-ec2-volume-snapshot-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected a refusal, got {answer!r}")
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ebs ListChangedBlocks serves a 200 diff when FirstSnapshotId is an empty EC2 snapshot instead of refusing it 400 ValidationException "Snapshot (<first-snapshot-id>) is empty"

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChangedBlocks

## Description
One net-new root cause in the EBS direct-API change-block diff.

Cause 1 of 1: ListChangedBlocks does not refuse an empty first snapshot.
Failing check ids: ebs__ec2.list-changed-blocks-from-an-empty-ec2-volume-snapshot-rejected

AWS: When FirstSnapshotId names a snapshot that contains no blocks — e.g. an EC2 CreateSnapshot of a volume that was never written, which ListSnapshotBlocks reports with Blocks == [] — ListChangedBlocks refuses the diff rather than returning a block list. Recorded behavior: HTTP 400, error code ValidationException, message "Snapshot (<first-snapshot-id>) is empty". Smithy (services/service-com-amazonaws-ebs-ebs/smithy-model/com-amazonaws-ebs-ebs.json): ListChangedBlocks errors include ValidationException (errorKind client, httpError 400, "The input fails to satisfy the constraints of the EBS direct APIs"), whose members are Message (ErrorMessage, @length 0..256) and Reason (ValidationExceptionReason). The model does not state this particular precondition, so the status/code/message above are recorded behavior only. Message template: the fixed text is "Snapshot (" ... ") is empty"; the only variable part is the snapshot id, taken from the request's FirstSnapshotId — the snap-… value in any one recording fills that slot and is not part of the requirement.

Emulator: the same call is answered HTTP 200 with a populated diff. In the replay the emulator returned {'ChangedBlocks': [{'BlockIndex': 9, 'SecondBlockToken': '…'}], 'ExpiryTime': …, 'VolumeSize': 1, 'BlockSize': 524288} — i.e. it computed the difference against the blockless parent and reported the child's one written block as changed, never testing whether the first snapshot holds any blocks. No ValidationException is raised for this case at all.

Why: a client that uses ListChangedBlocks to decide whether an incremental copy is possible from a given base gets the opposite answer. Against AWS the call is a hard 400 that tells the caller the base snapshot carries no data and the diff must be taken as a full ListSnapshotBlocks; against the emulator it silently succeeds, so backup/replication code takes the emulator's 200 as proof the lineage is diffable, never exercises its full-copy path, and its error handling for ValidationException/"is empty" is never reached. The same code hitting real AWS then fails on an unhandled ClientError.

Fix: the ListChangedBlocks handler's input/precondition validation in the ebs service crate — before building the diff, resolve FirstSnapshotId's block set and, when it is empty, return ValidationException (HTTP 400) with the message above; only then walk the two snapshots' blocks. The surrounding behavior the same check pins is already correct and must stay so: ListSnapshotBlocks on the blank EC2 parent returns Blocks == [], the written child lists and serves exactly its one block, and ListChangedBlocks from that written child to its own child returns 200 with just the newly written index.

Traces: ebs__ec2.list-changed-blocks-from-an-empty-ec2-volume-snapshot-rejected (mismatch: "expected a refusal, got {'ResponseMetadata': {'HTTPStatusCode': 200, …}, 'ChangedBlocks': [{'BlockIndex': 9, …}]}").

## Evidence
Check ebs__ec2.list-changed-blocks-from-an-empty-ec2-volume-snapshot-rejected.

Expected (AWS, asserted by the check):
  got == ("ValidationException", f"Snapshot ({parent}) is empty")
  i.e. HTTP 400, Error.Code = ValidationException, Error.Message = "Snapshot (<FirstSnapshotId>) is empty"

Actual (emulator):
  AssertionError: expected a refusal, got {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '180', ...}, 'RetryAttempts': 0}, 'ChangedBlocks': [{'BlockIndex': 9, 'SecondBlockToken': '6d36f48d…'}], 'ExpiryTime': datetime.datetime(2026, 12, 22, 0, 38, 31, tzinfo=tzlocal()), 'VolumeSize': 1, 'BlockSize': 524288}

Context established earlier in the same check and served correctly by the emulator:
  ListSnapshotBlocks(SnapshotId=<EC2 parent of a never-written 1 GiB gp3 volume>) -> Blocks == []
(the parent genuinely holds no blocks, which is exactly the condition AWS refuses on).

Smithy: ListChangedBlocks errors include ValidationException (client, httpError 400); ValidationException.Message targets ErrorMessage @length 0..256.

## Steps to Reproduce
1. ec2.create_volume(Size=1, AvailabilityZone=<first available zone>, VolumeType="gp3") and wait for state "available". Write nothing to it.
2. parent = ec2.create_snapshot(VolumeId=<that volume>)["SnapshotId"]; wait for state "completed".
3. child = ebs.start_snapshot(VolumeSize=1, ParentSnapshotId=parent)["SnapshotId"]; ebs.put_snapshot_block(SnapshotId=child, BlockIndex=9, BlockData=<512 KiB>, DataLength=524288, Checksum=<base64 sha256>, ChecksumAlgorithm="SHA256"); ebs.complete_snapshot(SnapshotId=child, ChangedBlocksCount=1); wait for state "completed".
4. Confirm ebs.list_snapshot_blocks(SnapshotId=parent)["Blocks"] == [].
5. Call ebs.list_changed_blocks(FirstSnapshotId=parent, SecondSnapshotId=child).
   Expected: ClientError, HTTP 400, Code ValidationException, Message "Snapshot (<parent>) is empty".
   Observed: HTTP 200 with ChangedBlocks == [{'BlockIndex': 9, 'SecondBlockToken': '...'}].
6. Sanity check that the correct path is untouched: a grandchild started from `child` with one block at index 17 must still make ebs.list_changed_blocks(FirstSnapshotId=child, SecondSnapshotId=grandchild) answer 200 with ChangedBlocks == [{'BlockIndex': 17, ...}].
