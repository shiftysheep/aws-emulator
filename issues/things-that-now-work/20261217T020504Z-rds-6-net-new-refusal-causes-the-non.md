Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.automated-backups-replication-nonexistent-source-instance-rejected rds.cross-region-backups-replication-of-absent-source-rejected rds.automated-snapshot-engine-version-upgrade-rejected rds.export-only-list-over-size-cap-rejected rds.log-file-portion-marker-past-the-end-returns-no-data-and-the-same-marker rds.log-file-portion-reads-a-non-positive-line-count-as-no-limit rds.rds-create-db-instance-refuses-max-allocated-storage-below-the-allocation rds.rds-max-allocated-storage-equal-to-the-allocation-is-kept-at-create-and-cleared-by-modify
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.automated-backups-replication-nonexistent-source-instance-rejected|run#11|AssertionError|assert err_stop.get("Code") == _ERR_STOP_NOT_REPLICATING, (
Issue-Key: rds.cross-region-backups-replication-of-absent-source-rejected|run#22|AssertionError|assert (code, _masked(message, run_values)) == (
Issue-Key: rds.automated-snapshot-engine-version-upgrade-rejected|run#24|AssertionError|assert refused == ("InvalidDBSnapshotState",
Issue-Key: rds.export-only-list-over-size-cap-rejected|run#31|AssertionError|assert got == ("InvalidParameterValue",
Issue-Key: rds.log-file-portion-marker-past-the-end-returns-no-data-and-the-same-marker|run#21|AssertionError|assert past.get("Marker") == beyond, (
Issue-Key: rds|DownloadDBLogFilePortion|InvalidParameterValue
Issue-Key: rds.rds-create-db-instance-refuses-max-allocated-storage-below-the-allocation|run#8|AssertionError|assert got == ("InvalidParameterCombination", message), (
Issue-Key: rds|CreateDBInstance|InvalidParameterCombination
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: ac99f90b8f7e21ade2b771a3e552926632cf4b6c

# rds: 6 net-new refusal causes — the non-replicating Stop is coded DBInstanceNotFound, three refusal messages are emulator-authored (automated snapshot, ExportOnly cap, MaxAllocatedStorage), DownloadDBLogFilePortion refuses a non-positive NumberOfLines and drops the echoed Marker

> _Note: this issue was identified against the code base at commit `ac99f90b8f7e21ade2b771a3e552926632cf4b6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopDBInstanceAutomatedBackupsReplication

## Description
Six net-new root causes, each a refusal RDS makes differently from AWS. (Related open issues 20261216T232132Z-rds-refusals-carry-the-wrong-error-code-the and 20261210T024240Z-rds-8-net-new-causes-three-refusals-aws describe the same family from other checks; neither owns the replay keys listed here.)

Cause 1 of 6: StopDBInstanceAutomatedBackupsReplication answers a source lookup instead of a replication-state refusal.
AWS: Smithy binds exactly two errors to StopDBInstanceAutomatedBackupsReplication — DBInstanceNotFoundFault (awsQueryError DBInstanceNotFound, 404) and InvalidDBInstanceStateFault (awsQueryError InvalidDBInstanceState, 400). Called in the SOURCE Region for a SourceDBInstanceArn that is not replicating to the calling Region, AWS answers ('InvalidDBInstanceState', 'DB Instance <source-db-instance-arn> is not replicating to the current region.') — fixed text 'DB Instance ' and ' is not replicating to the current region.', with the ARN taken from the request. Only Start (and Stop called in the DESTINATION Region) answers ('DBInstanceNotFound', 'Requested DB Instance <id> not found in source region <region>').
Emulator: Stop in the source Region answers ('DBInstanceNotFound', 'Requested DB Instance <id> not found in source region <region>') — it runs the source lookup Start runs, and never reaches the replication-state check.
Why: the two refusals mean different things. A client distinguishing 'this instance does not exist' from 'this instance exists but is not replicating here' gets the wrong answer, with the wrong HTTP status (404 rather than 400) and a message that names a region problem that is not the problem.
Fix: the StopDBInstanceAutomatedBackupsReplication handler — order the checks so that, in the source Region, the replication-state check runs and raises InvalidDBInstanceStateFault.
Traces: rds.automated-backups-replication-nonexistent-source-instance-rejected, rds.cross-region-backups-replication-of-absent-source-rejected.

Cause 2 of 6: ModifyDBSnapshot's automated-snapshot refusal is worded by the emulator.
AWS: Smithy binds InvalidDBSnapshotStateFault (awsQueryError InvalidDBSnapshotState, 400) to ModifyDBSnapshot. Modifying an automated snapshot answers ('InvalidDBSnapshotState', "RDS can't modify automated snapshots, shared snapshots, or public snapshots.") — the whole message is fixed text with no variable part.
Emulator: it answers ('InvalidDBSnapshotState', 'DB snapshot <snapshot-id> is an automated snapshot and cannot be modified; copy it to a manual DB snapshot and modify the copy') — an emulator-authored sentence that also interpolates the snapshot id AWS does not name.
Why: the code is right but the message is not AWS's, so message-matching clients and logs diverge, and the message asserts a remedy AWS's wording does not.
Fix: the ModifyDBSnapshot handler's refusal wording.
Traces: rds.automated-snapshot-engine-version-upgrade-rejected.

Cause 3 of 6: StartExportTask caps ExportOnly by entry count with an emulator-authored message.
AWS: recorded behavior only for the wording (the model types ExportOnly as an unconstrained StringList and binds InvalidExportOnlyFault, but the recorded refusal is ('InvalidParameterValue', 'The ExportOnly list exceeds the maximum allowed size of 200 KB.')). The cap is on the list's total size — 200 KB, documented at AuroraUserGuide/aurora-export-snapshot.Considerations.html — and the whole message is fixed text with no variable part. No export task is left behind, and a one-entry list starts the export.
Emulator: it answers ('InvalidParameterValue', 'ExportOnly carries 17000 entries: this emulator serves at most 32') — a cap of 32 entries that AWS does not have, in a message that names the emulator itself.
Why: a client with a legitimate 33-to-many-entry ExportOnly list (well under 200 KB) is refused outright, and the refusal text advertises the emulator rather than the AWS rule.
Fix: the StartExportTask handler's ExportOnly validation — bound the serialized list size at 200 KB and word the message as AWS does.
Traces: rds.export-only-list-over-size-cap-rejected.

Cause 4 of 6: DownloadDBLogFilePortion does not echo a Marker that is past the end of the file.
AWS: Smithy marks DownloadDBLogFilePortion paginated with inputToken Marker / outputToken Marker, and the output carries Marker, LogFileData and AdditionalDataPending. Reading with a Marker positioned past the end of the log returns no LogFileData, AdditionalDataPending false, and the SAME Marker the request carried.
Emulator: it answers Marker None.
Why: a paginating client that polls a log tail loses its cursor the moment it runs past the end — the next read has no Marker to resume from, so it must restart the file from '0'.
Fix: the DownloadDBLogFilePortion handler's marker handling — echo the requested marker when the read yields nothing.
Traces: rds.log-file-portion-marker-past-the-end-returns-no-data-and-the-same-marker.

Cause 5 of 6: DownloadDBLogFilePortion refuses a non-positive NumberOfLines.
AWS: NumberOfLines is a plain optional Integer in the model with no @range, and a non-positive value is read as 'no limit': the read returns the whole remaining file, AdditionalDataPending false, and a freshly issued Marker.
Emulator: it answers HTTP 400 ('InvalidParameterValue', 'invalid value for NumberOfLines: must not be negative') — an unmodelled refusal with an emulator-authored message.
Why: a client that passes 0 or a negative line count (a common 'everything' idiom, and what AWS's own pageSize binding permits) is refused where AWS serves the whole file.
Fix: the DownloadDBLogFilePortion handler's NumberOfLines handling — treat a non-positive count as unlimited instead of raising.
Traces: rds.log-file-portion-reads-a-non-positive-line-count-as-no-limit.

Cause 6 of 6: MaxAllocatedStorage is validated with a '10 percent' rule AWS does not have.
AWS: MaxAllocatedStorage is a plain IntegerOptional on CreateDBInstance and ModifyDBInstance. A MaxAllocatedStorage BELOW AllocatedStorage is refused with ('InvalidParameterCombination', 'Max storage size must be greater than storage size') — the whole message is fixed text. A MaxAllocatedStorage EQUAL to AllocatedStorage is accepted at create and kept (DescribeDBInstances reports it), and setting it back to the allocation via ModifyDBInstance turns autoscaling off by clearing MaxAllocatedStorage from the instance, applying at once even with ApplyImmediately=False.
Emulator: both the below-allocation and the equal-to-allocation requests are refused with ('InvalidParameterCombination', 'The maximum allocated storage must be increased by at least 10 percent.') — one emulator-authored rule and message standing in for AWS's two distinct behaviors.
Why: the refusal a client gets for a genuinely invalid request carries the wrong message, and a perfectly valid create (threshold equal to the allocation) is refused outright, so storage autoscaling cannot be configured or turned off the way AWS documents it.
Fix: the MaxAllocatedStorage validation shared by the CreateDBInstance and ModifyDBInstance handlers, and the DBInstance state's clearing of MaxAllocatedStorage when it is set equal to AllocatedStorage.
Traces: rds.rds-create-db-instance-refuses-max-allocated-storage-below-the-allocation, rds.rds-max-allocated-storage-equal-to-the-allocation-is-kept-at-create-and-cleared-by-modify.

## Evidence
rds.automated-backups-replication-nonexistent-source-instance-rejected — AssertionError: Stop on the same ARN: expected InvalidDBInstanceState, got {'Type': 'Sender', 'Code': 'DBInstanceNotFound', 'Message': 'Requested DB Instance sim2real-dbi-eb9d91e5ae97 not found in source region us-west-2'}. Expected message 'DB Instance <arn> is not replicating to the current region.'
rds.cross-region-backups-replication-of-absent-source-rejected — AssertionError: Stop in the source Region answered ('DBInstanceNotFound', 'Requested DB Instance <id> not found in source region <region>'); expected ('InvalidDBInstanceState', 'DB Instance <arn> is not replicating to the current region.'). Model: the operation binds only DBInstanceNotFoundFault (404) and InvalidDBInstanceStateFault (400).

rds.automated-snapshot-engine-version-upgrade-rejected — AssertionError: upgrading automated snapshot to 11.4.4 gave ('InvalidDBSnapshotState', 'DB snapshot rds:<id>-2026-12-17-01-32 is an automated snapshot and cannot be modified; copy it to a manual DB snapshot and modify the copy'); expected ('InvalidDBSnapshotState', "RDS can't modify automated snapshots, shared snapshots, or public snapshots.").

rds.export-only-list-over-size-cap-rejected — AssertionError: an ExportOnly list of 221000 bytes answered ('InvalidParameterValue', 'ExportOnly carries 17000 entries: this emulator serves at most 32'); expected ('InvalidParameterValue', 'The ExportOnly list exceeds the maximum allowed size of 200 KB.').

rds.log-file-portion-marker-past-the-end-returns-no-data-and-the-same-marker — AssertionError: a Marker past the end was answered with Marker None, not '2:50000176'.

rds.log-file-portion-reads-a-non-positive-line-count-as-no-limit — botocore.exceptions.ClientError: An error occurred (InvalidParameterValue) when calling the DownloadDBLogFilePortion operation: invalid value for NumberOfLines: must not be negative. Model: NumberOfLines is a plain Integer, and the operation is paginated with pageSize NumberOfLines.

rds.rds-create-db-instance-refuses-max-allocated-storage-below-the-allocation — AssertionError: MaxAllocatedStorage=19 over AllocatedStorage=20 was refused with ('InvalidParameterCombination', 'The maximum allocated storage must be increased by at least 10 percent.'), expected ('InvalidParameterCombination', 'Max storage size must be greater than storage size').
rds.rds-max-allocated-storage-equal-to-the-allocation-is-kept-at-create-and-cleared-by-modify — botocore.exceptions.ClientError: An error occurred (InvalidParameterCombination) when calling the CreateDBInstance operation: The maximum allocated storage must be increased by at least 10 percent. (AllocatedStorage=20, MaxAllocatedStorage=20 — AWS accepts this.)

## Steps to Reproduce
1. StopDBInstanceAutomatedBackupsReplication(SourceDBInstanceArn=arn:aws:rds:<region>:<account>:db:<an id no instance has>) in the SOURCE Region — observe DBInstanceNotFound/404 instead of InvalidDBInstanceState/400 'DB Instance <arn> is not replicating to the current region.'
2. Create a DB instance with BackupRetentionPeriod>=1, wait for an automated snapshot, then ModifyDBSnapshot(DBSnapshotIdentifier=<rds:…automated id>, EngineVersion=<a newer version>) — compare the message.
3. StartExportTask with ExportOnly=[f'sales.s{i:06d}' for i in range(17000)] — compare the message, and note a 33-entry list is also refused.
4. DownloadDBLogFilePortion(Marker='<file>:<offset past EOF>', NumberOfLines=1) — Marker comes back None instead of the requested marker.
5. DownloadDBLogFilePortion(Marker='0', NumberOfLines=0) and NumberOfLines=-1 — refused with InvalidParameterValue instead of returning the whole file.
6. CreateDBInstance(AllocatedStorage=20, MaxAllocatedStorage=19) — wrong message; CreateDBInstance(AllocatedStorage=20, MaxAllocatedStorage=20) — refused where AWS accepts and keeps it.
