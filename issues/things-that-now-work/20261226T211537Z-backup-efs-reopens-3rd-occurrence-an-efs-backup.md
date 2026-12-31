Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system backup__efs.efs-restore-copies-source-tags-only-when-requested backup__efs.restore-from-deleted-efs-recovery-point-rejected
Issue-Key: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system|_poll#18|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Key: backup__efs.efs-restore-copies-source-tags-only-when-requested|_poll#20|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Key: backup__efs.restore-from-deleted-efs-recovery-point-rejected|_poll#18|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Finder-Service: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: e75f91bfb230d525039873823556a32d99199d87

# backup__efs: REOPENS (3rd occurrence) — an EFS backup job still never leaves State CREATED, so DescribeBackupJob never settles and no recovery point is ever completed

> _Note: this issue was identified against the code base at commit `e75f91bfb230d525039873823556a32d99199d87`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBackupJob

## Description
REOPENS 20261221T234750Z-backup-efs-reopens-an-efs-backup-job-still.md (which itself reopened 20261217T000545Z-backup-efs-an-efs-backup-job-never-leaves.md): both were marked fixed, yet the same divergence is still served. This is NOT a new defect — the previous fixes only moved the job record's ExpectedCompletionDate (it is now CreationDate + 3 s rather than + 0.5 s); the job itself is still never advanced past creation.

One net-new root cause (Cause 1 of 1).

Cause 1 of 1: a StartBackupJob against an EFS file system is accepted, and every subsequent DescribeBackupJob read returns the as-created job record forever — State 'CREATED', PercentDone '0.0', BackupSizeInBytes 0, BytesTransferred 0, no CompletionDate — long past the ExpectedCompletionDate the emulator itself published. All three failing backup__efs checks exhaust their poll budget in that one DescribeBackupJob loop, so nothing downstream of a completed backup (recovery-point completion, restore, restore-from-deleted refusal, tag copying) can be reached at all. Failing checks: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system, backup__efs.efs-restore-copies-source-tags-only-when-requested, backup__efs.restore-from-deleted-efs-recovery-point-rejected.

AWS: Smithy (services/service-com-amazonaws-backup-cryocontrollerusermanager, com.amazonaws.backup) models BackupJobState as the enum CREATED, PENDING, RUNNING, ABORTING, ABORTED, COMPLETED, FAILED, EXPIRED, PARTIAL, and DescribeBackupJobOutput carries State alongside the progress members PercentDone, BytesTransferred, BackupSizeInBytes, CompletionDate and ExpectedCompletionDate ("The date and time that a job to back up resources is expected to be completed"). Those non-terminal states and the progress members exist because a backup job is asynchronous: StartBackupJob returns immediately with a BackupJobId and a reserved RecoveryPointArn, the job is observed in CREATED/PENDING, moves through RUNNING, and reaches COMPLETED with PercentDone '100.0' and CompletionDate set — normally no later than the published ExpectedCompletionDate. Recorded behavior for EFS: the checks poll DescribeBackupJob until State is one of COMPLETED/FAILED/ABORTED/EXPIRED/PARTIAL, then assert State == 'COMPLETED' and that the recovery point named by RecoveryPointArn reads Status 'COMPLETED' in its vault and is listed by ListRecoveryPointsByResource under the source file system's ARN.

Emulator: StartBackupJob answers HTTP 200 with a BackupJobId, a RecoveryPointArn, ResourceType 'EFS', PercentDone '0.0' and an ExpectedCompletionDate three seconds after CreationDate. Every later DescribeBackupJob answers HTTP 200 with exactly that unchanged record: State 'CREATED', PercentDone '0.0', BackupSizeInBytes 0, BytesTransferred 0, CompletionDate absent. The state never advances, so the poll never settles and the checks end with "AssertionError: the backup job never settled; last read was {...}" after the full budget.

Why: a client that starts a backup and waits for it — the documented AWS Backup pattern, and the only way to know a backup exists — waits forever instead of reaching a terminal state. No recovery point ever becomes restorable, so DescribeRecoveryPoint, GetRecoveryPointRestoreMetadata, StartRestoreJob and DeleteRecoveryPoint can never be exercised against real backup data, and EFS backup/restore is unusable end to end even though every control-plane call returns 200. Because the job is stuck non-terminal rather than refused, the failure is silent: the client sees success and then hangs.

Fix: the backup service's backup-job lifecycle/progression component and the job state it owns — the job record StartBackupJob writes for ResourceType EFS is never advanced (DescribeBackupJob's handler only reads it back), and the recovery point it points at is never completed. A started job must progress to a terminal state (COMPLETED) with PercentDone '100.0' and CompletionDate set, no later than the ExpectedCompletionDate it publishes, and the recovery point must become describable with Status 'COMPLETED' and listed under the source resource once the job is terminal. Note the related open issue 20261226T125407Z-backup-efs-startrestorejob-reports-status-completed-but-creates.md (StartRestoreJob reports COMPLETED but creates no file system) is a different cause and does not cover this one; 20261226T125407Z-backup-a-just-started-efs-backup-job-is.md describes the opposite symptom under the plain `backup` heading (jobs terminal on the first read) and likewise does not cover it.

Traces: the three failing checks above, each failing in the same DescribeBackupJob poll.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (46/52 checks passed, bootstrap_signal false). Per-service line: backup__efs 0/3 (0%) 3 failed. None of the three checks is marked ALREADY FILED or OWNED (the two issues that previously owned these replay keys are both in the fixed set).

Expected (AWS): DescribeBackupJob eventually reports State 'COMPLETED' with PercentDone '100.0' and a CompletionDate, within the window its own ExpectedCompletionDate implies, and the recovery point it names reads Status 'COMPLETED'.

Actual (emulator): every DescribeBackupJob read is HTTP 200 with the unchanged created record, e.g.
  {'BackupJobId': '<id>', 'BackupVaultName': '<vault>', 'BackupVaultArn': 'arn:aws:backup:<region>:<account>:backup-vault:<vault>', 'RecoveryPointArn': 'arn:aws:backup:<region>:<account>:recovery-point:<id>', 'ResourceArn': 'arn:aws:elasticfilesystem:<region>:<account>:file-system/<fs-id>', 'ResourceType': 'EFS', 'ResourceName': '<fs-id>', 'State': 'CREATED', 'PercentDone': '0.0', 'BackupSizeInBytes': 0, 'BytesTransferred': 0, 'IsParent': False, 'CreationDate': <t0>, 'ExpectedCompletionDate': <t0 + 3 s>, 'StartBy': <t0 + 8 h>}
with no CompletionDate, followed by:
  File "check_backup__efs_<check>.py", line 55, in _poll
    raise AssertionError(f"{what} never settled; last read was {value!r}")
  AssertionError: the backup job never settled; last read was {...}

All three checks fail at the identical frame — `done = _poll(lambda: backup.describe_backup_job(BackupJobId=job_id), ...)`:
  - backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system (line 237)
  - backup__efs.efs-restore-copies-source-tags-only-when-requested (line 201)
  - backup__efs.restore-from-deleted-efs-recovery-point-rejected (line 247)

The ids, vault names, role ARNs, file-system ids, account, region and timestamps above are per-run values and are not requirements; the requirement is the state progression and the progress members that accompany it.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create an IAM role trusted by backup.amazonaws.com with the AWS-managed Backup policy attached, and create a backup vault.
3. Create an EFS file system and wait for LifeCycleState 'available'.
4. Call backup StartBackupJob with that vault, the file system's ARN as ResourceArn and the role as IamRoleArn; note BackupJobId, RecoveryPointArn and ExpectedCompletionDate.
5. Poll backup DescribeBackupJob(BackupJobId=<id>) past the returned ExpectedCompletionDate. Expect State to advance to 'COMPLETED' with PercentDone '100.0' and a CompletionDate; observe State 'CREATED' with PercentDone '0.0' and no CompletionDate on every read, indefinitely.
6. Call DescribeRecoveryPoint on the returned RecoveryPointArn: it never reads Status 'COMPLETED', so no restore can be started from it.
7. Replay the behavioral suite simparity-behavioral-aws-v1 and read the backup__efs section: all three checks fail in that poll.
