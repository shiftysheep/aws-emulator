Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: docdb__kms.copy-unencrypted-snapshot-with-kms-key-rejected
Issue-Key: docdb__kms.copy-unencrypted-snapshot-with-kms-key-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.docdb#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.docdb#AmazonRDSv19 com.amazonaws.kms#TrentService
Issue-Commit: 3b52455b95d8a9ae826e8b01bb3d0809c0f6aeba

# DocDB CopyDBClusterSnapshot accepts KmsKeyId on an unencrypted source snapshot and mints an encrypted copy instead of refusing with InvalidParameterValue

> _Note: this issue was identified against the code base at commit `3b52455b95d8a9ae826e8b01bb3d0809c0f6aeba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyDBClusterSnapshot

## Description
Cause 1 of 1: CopyDBClusterSnapshot does not enforce the "cannot add encryption while copying" rule, so a KmsKeyId supplied against an UNENCRYPTED source cluster snapshot is honoured rather than refused, and a snapshot that should never exist is created.

AWS: the Smithy model for DocumentDB (com-amazonaws-docdb-amazonrdsv19) documents CopyDBClusterSnapshotMessage.KmsKeyId with the explicit rule: "If you copy an unencrypted cluster snapshot and specify a value for the KmsKeyId parameter, an error is returned." The recorded behavior for that refusal is HTTP 400 with error code `InvalidParameterValue` and the message `Copying unencrypted cluster with encryption is not supported` — that whole sentence is FIXED text for this error class; it carries no values from the request or state. The refusal is terminal: no target snapshot is created, so a subsequent DescribeDBClusterSnapshots on the target identifier is itself refused with HTTP 404, code `DBClusterSnapshotNotFoundFault`, message `DBClusterSnapshot not found: <TargetDBClusterSnapshotIdentifier>` — fixed text `DBClusterSnapshot not found: ` plus the target identifier taken verbatim from the request. (`InvalidParameterValue` is the service-common query error, not one of the six operation-bound errors the model lists; the operation-bound KMSKeyNotAccessibleFault covers an inaccessible key, not this class.) The legal neighbour that must keep working: the same copy with KmsKeyId OMITTED is accepted and the copy stays unencrypted — StorageEncrypted false and NO KmsKeyId member in the DBClusterSnapshot.

Emulator: the call returns HTTP 200 with a fully-formed DBClusterSnapshot for the target identifier, Status `copying`, and — worse — the copy is reported as encrypted under the supplied key: `StorageEncrypted: True` and `KmsKeyId` echoing the KMS key ARN that was passed, with SourceDBClusterSnapshotArn pointing at the unencrypted source. So the emulator both skips the refusal and claims it encrypted a copy of plaintext data. (Generated identifiers, ARNs, account/region values and timestamps in the replay output are environment-specific and are not part of the requirement.)

Why: a client relying on AWS's behavior gets two wrong answers. First, code that probes whether encryption can be added during a copy — a common migration pattern, since on real AWS the only way to encrypt an unencrypted cluster is restore-then-encrypt, not copy — is told the shortcut works, and will ship a path that fails only against real AWS. Second, and more damaging, the emulator asserts StorageEncrypted=true on data that was never encrypted, so compliance/audit logic that reads StorageEncrypted or KmsKeyId off a copied snapshot to prove encryption-at-rest passes against the emulator and is wrong. Error-handling branches keyed on InvalidParameterValue are also never exercised, and the stray accepted snapshot leaks into the account's snapshot quota.

Fix: belongs in the DocDB CopyDBClusterSnapshot handler's input validation — before the target snapshot is minted, resolve the source snapshot and, when its StorageEncrypted is false and KmsKeyId is present in the request, return the InvalidParameterValue refusal and create nothing (no partial target record, nothing describable, nothing counted against the quota). The encryption fields of the copy must be derived from the source snapshot rather than from the request's KmsKeyId.

Traces: docdb__kms.copy-unencrypted-snapshot-with-kms-key-rejected (the assertion fires at _refusal(...) with "expected a refusal, but the call succeeded", reporting the 200 DBClusterSnapshot described above). No open issue covers CopyDBClusterSnapshot; the nearest DocDB snapshot issue, 20261228T012811Z-docdb-elastic-createclustersnapshot-error-response.md, is a different service (DocDB Elastic) and a different operation.

## Evidence
Check: docdb__kms.copy-unencrypted-snapshot-with-kms-key-rejected

Setup (all succeeded): a KMS key is created; a DocDB cluster is created with StorageEncrypted=false; CreateDBClusterSnapshot takes a snapshot of it, and the snapshot correctly reads StorageEncrypted=false.

Request under test: CopyDBClusterSnapshot(SourceDBClusterSnapshotIdentifier=<unencrypted snapshot>, TargetDBClusterSnapshotIdentifier=<new id>, KmsKeyId=<arn:aws:kms:...:key/...>, Tags=[...])

EXPECTED (AWS / Smithy KmsKeyId doc: "If you copy an unencrypted cluster snapshot and specify a value for the KmsKeyId parameter, an error is returned."):
  HTTP 400
  Error.Code    = InvalidParameterValue
  Error.Message = Copying unencrypted cluster with encryption is not supported
  and no target snapshot exists afterwards, so DescribeDBClusterSnapshots(DBClusterSnapshotIdentifier=<target>) gives
  HTTP 404, Error.Code = DBClusterSnapshotNotFoundFault, Error.Message = "DBClusterSnapshot not found: <target id>"

ACTUAL (emulator):
  HTTP 200 with a DBClusterSnapshot:
    Status           = 'copying'
    StorageEncrypted = True          <-- claims encryption of an unencrypted source
    KmsKeyId         = 'arn:aws:kms:<region>:<account>:key/<uuid>'   <-- the request's key, honoured
    SnapshotType     = 'manual', PercentProgress = 0, Engine = 'docdb'
    SourceDBClusterSnapshotArn = <ARN of the unencrypted source snapshot>
  Harness assertion: AssertionError: expected a refusal, but the call succeeded: {'DBClusterSnapshot': {... 'StorageEncrypted': True, 'KmsKeyId': 'arn:aws:kms:...:key/...' ...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

The source snapshot's own StorageEncrypted=False assertion passed immediately before, so the emulator had the information needed to refuse.

## Steps to Reproduce
1. CreateDBSubnetGroup with two subnet ids.
2. CreateDBCluster(Engine='docdb', StorageEncrypted=False, DBSubnetGroupName=<group>, BackupRetentionPeriod=1, DeletionProtection=False); wait until Status == 'available'.
3. CreateDBClusterSnapshot(DBClusterSnapshotIdentifier=<snap>, DBClusterIdentifier=<cluster>); wait until Status == 'available' and confirm StorageEncrypted is False.
4. CreateKey in KMS and take its ARN.
5. Call CopyDBClusterSnapshot(SourceDBClusterSnapshotIdentifier=<snap>, TargetDBClusterSnapshotIdentifier=<new id>, KmsKeyId=<key ARN>).
   Expected: HTTP 400, InvalidParameterValue, "Copying unencrypted cluster with encryption is not supported".
   Observed: HTTP 200 with a DBClusterSnapshot whose StorageEncrypted is True and whose KmsKeyId is the supplied key ARN.
6. Call DescribeDBClusterSnapshots(DBClusterSnapshotIdentifier=<new id>).
   Expected: HTTP 404, DBClusterSnapshotNotFoundFault, "DBClusterSnapshot not found: <new id>".
   Observed: the wrongly-accepted copy is returned.
7. Regression guard (must still pass): the same CopyDBClusterSnapshot with KmsKeyId omitted is accepted and the copy reads StorageEncrypted=False with no KmsKeyId member.
