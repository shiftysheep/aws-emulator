Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup.delete-recovery-point-wrong-state-rejected
Issue-Shape-Id: com.amazonaws.backup#CryoControllerUserManager
Issue-Key: backup.delete-recovery-point-wrong-state-rejected|run#19|AssertionError|assert job_state_before != "COMPLETED", (
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager
Issue-Commit: b1c8962fd87851ece5209e1ce8c274fc9b8b78a3

# backup: StartBackupJob settles an EFS backup job terminal (COMPLETED) at creation, so DescribeBackupJob never reports a non-terminal state and DeleteRecoveryPoint's in-progress ResourceNotFoundException refusal is unreachable

> _Note: this issue was identified against the code base at commit `b1c8962fd87851ece5209e1ce8c274fc9b8b78a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBackupJob

## Description
One net-new root cause (Cause 1 of 1).

Cause 1 of 1: a backup job started against an EFS file-system ARN is already in a terminal state on the very first DescribeBackupJob that follows StartBackupJob, so no client can ever observe CREATED/PENDING/RUNNING for an EFS backup, and the window in which the reserved RecoveryPointArn is not yet a queryable recovery point does not exist. Failing check: backup.delete-recovery-point-wrong-state-rejected.

Related-but-not-covering: open issue 20261230T182804Z-backup-dynamodb-iam-sts-backup-startbackupjob-settles-a-dynamodb-backup-job-terminal.md describes the same synchronous settling for a DynamoDB table ARN, and 20261226T125407Z-backup-dynamodb-iam-stopbackupjob-of-a-just-started.md describes it from StopBackupJob's side. Neither carries this check's replay key (the suite marks this check neither ALREADY FILED nor OWNED) and neither covers the EFS resource type or the recovery-point visibility consequence below, so it is filed here and those issues are named for the fixer; a single state-machine fix in StartBackupJob should close all three.

AWS: Smithy (services/service-com-amazonaws-backup-cryocontrollerusermanager) — StartBackupJob PUT /backup-jobs returns 200 with BackupJobId, RecoveryPointArn and CreationDate; for an EFS resource the RecoveryPointArn is returned immediately, before the data transfer runs. DescribeBackupJob GET /backup-jobs/{BackupJobId} returns State of enum BackupJobState (CREATED, PENDING, RUNNING, ABORTING, ABORTED, COMPLETED, FAILED, EXPIRED, PARTIAL) alongside PercentDone, BytesTransferred, CompletionDate and ExpectedCompletionDate. In AWS a job created moments earlier is still non-terminal — DescribeBackupJob reports CREATED, PENDING or RUNNING — and reaches COMPLETED only after the backup actually runs (for EFS, typically minutes). While the job is non-terminal the reserved recovery point is not yet indexed in the vault: DescribeRecoveryPoint and DeleteRecoveryPoint (DELETE /backup-vaults/{BackupVaultName}/recovery-points/{RecoveryPointArn}, both declaring ResourceNotFoundException) are refused HTTP 400 ResourceNotFoundException with the message 'Cannot find recovery point' — fixed text with no variable parts. Only once the job is COMPLETED does DescribeRecoveryPoint return Status COMPLETED and DeleteRecoveryPoint answer 200; after the delete, both the read and a repeat delete go back to 400 ResourceNotFoundException / 'Cannot find recovery point'.

Emulator: the DescribeBackupJob issued immediately after a successful StartBackupJob (backup vault created, EFS file system created and waited to LifeCycleState 'available', backup.amazonaws.com-trusted IAM role with AWSBackupServiceRolePolicyForBackup attached, ResourceArn = the file system's FileSystemArn) reports State 'COMPLETED'. The start handler settles the job synchronously instead of recording it non-terminal and advancing it, so CREATED/PENDING/RUNNING, PercentDone/BytesTransferred progress and ExpectedCompletionDate are unreachable for EFS jobs, and the recovery point is fully queryable the instant StartBackupJob returns. Because the check aborts on that first state read, the refusals it also covers — the in-progress DeleteRecoveryPoint 400 ResourceNotFoundException 'Cannot find recovery point', the post-completion DescribeRecoveryPoint Status 'COMPLETED', the successful delete, and the already-deleted repeat delete refused 400 ResourceNotFoundException 'Cannot find recovery point' — were never exercised in this replay and must be verified with the same replay.

Why: a client that polls a backup job to completion, reports progress, or relies on a recovery point only becoming addressable once its job settles sees a job that was finished before it was ever observed. Code that distinguishes 'reserved but not yet created' from 'created' by the ResourceNotFoundException / 'Cannot find recovery point' refusal gets a success where AWS refuses, so delete-while-running protections and stop/cancel flows are silently inoperative against this emulator; conversely any waiter written against AWS's non-terminal states is never exercised.

Fix: the StartBackupJob handler in the backup service and the backup-job/recovery-point state it writes (read by the DescribeBackupJob, DescribeRecoveryPoint and DeleteRecoveryPoint handlers) — record a started job in a non-terminal state for every resource type including EFS, advance it to COMPLETED on a later tick, and index the recovery point into the vault only at that transition, so that until then DescribeRecoveryPoint and DeleteRecoveryPoint refuse HTTP 400 ResourceNotFoundException with the message 'Cannot find recovery point'.

Traces: backup.delete-recovery-point-wrong-state-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (153/164 checks passed, bootstrap_signal false). Per-service line: backup 61/62 (98%) 1 failed. The check is marked neither ALREADY FILED nor OWNED.

backup.delete-recovery-point-wrong-state-rejected — verdict 'mismatch':
  File "check_backup_delete_recovery_point_wrong_state_rejected.py", line 51, in run
    assert job_state_before != "COMPLETED", (
  AssertionError: the job completed before the negative could be observed; the EFS backup was faster than this check's timing assumption

Expected: the DescribeBackupJob issued directly after StartBackupJob for an EFS FileSystemArn reports a non-terminal State (CREATED/PENDING/RUNNING); while non-terminal, DeleteRecoveryPoint on the returned RecoveryPointArn is refused HTTP 400 ResourceNotFoundException with message 'Cannot find recovery point' and DescribeRecoveryPoint likewise 404s; after the job reaches COMPLETED, DescribeRecoveryPoint returns Status 'COMPLETED', DeleteRecoveryPoint answers 200, and a repeat DeleteRecoveryPoint on the now-deleted ARN is refused HTTP 400 ResourceNotFoundException 'Cannot find recovery point'.
Observed: State 'COMPLETED' on the first read — the job was terminal before the in-progress negative could be issued, so the in-progress refusal and all downstream assertions above were unreachable in this replay.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create an IAM role trusted by backup.amazonaws.com and attach arn:aws:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForBackup; create a backup vault with CreateBackupVault.
3. Create an EFS file system (CreationToken set, PerformanceMode generalPurpose), tag it, and wait until DescribeFileSystems reports LifeCycleState 'available'; take its FileSystemArn.
4. Call backup StartBackupJob with that BackupVaultName, the FileSystemArn as ResourceArn and the role ARN; note BackupJobId and RecoveryPointArn (the latter must be returned immediately).
5. Immediately call backup DescribeBackupJob with that BackupJobId. Expect State in {CREATED, PENDING, RUNNING}; observe State 'COMPLETED'.
6. While the job should still be running, call DeleteRecoveryPoint with that BackupVaultName and RecoveryPointArn. Expect HTTP 400 ResourceNotFoundException with message 'Cannot find recovery point', and DescribeRecoveryPoint to 404 as well.
7. Wait for the job to reach COMPLETED, then DescribeRecoveryPoint (expect Status 'COMPLETED'), DeleteRecoveryPoint (expect 200), and DeleteRecoveryPoint again (expect HTTP 400 ResourceNotFoundException 'Cannot find recovery point').
8. Replay the behavioral suite simparity-behavioral-aws-v1 and read the backup section.
