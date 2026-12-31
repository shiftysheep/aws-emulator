Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__dynamodb__iam__sts.stop-backup-job-terminal-and-unknown-job-rejected
Issue-Key: backup__dynamodb__iam__sts.stop-backup-job-terminal-and-unknown-job-rejected|run#10|AssertionError|assert first_state in _NON_TERMINAL, (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 2d35b476ac06a4fa5d01263c08fb96b20d1b85b5

# backup: StartBackupJob settles a DynamoDB backup job terminal (COMPLETED) at creation, so DescribeBackupJob never reports a non-terminal state and StopBackupJob's accept path is unreachable

> _Note: this issue was identified against the code base at commit `2d35b476ac06a4fa5d01263c08fb96b20d1b85b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBackupJob

## Description
One net-new root cause (Cause 1 of 1).

Cause 1 of 1: a backup job started against a DynamoDB table ARN is already in a terminal state on the very first DescribeBackupJob that follows StartBackupJob, so no client can ever observe CREATED/PENDING/RUNNING, and StopBackupJob can never be issued against an active job.

Related-but-not-covering: open issue 20261226T125407Z-backup-dynamodb-iam-stopbackupjob-of-a-just-started.md describes the same synchronous settling seen from StopBackupJob's side (check backup__dynamodb__iam.stop-backup-job-leaves-no-recovery-point). It does not carry this check's replay key (the suite marks this check neither ALREADY FILED nor OWNED), so it is filed here and named for the fixer; closing one should close both.

AWS: Smithy (services/service-com-amazonaws-backup-cryocontrollerusermanager) — StartBackupJob PUT /backup-jobs returns 200 with BackupJobId/RecoveryPointArn/CreationDate; DescribeBackupJob GET /backup-jobs/{BackupJobId} returns State of enum BackupJobState with values CREATED, PENDING, RUNNING, ABORTING, ABORTED, COMPLETED, FAILED, EXPIRED, PARTIAL, plus StatusMessage, PercentDone, CompletionDate; StopBackupJob POST /backup-jobs/{BackupJobId} returns 200 with an empty body and declares InvalidRequestException and ResourceNotFoundException among its errors. In AWS a job created moments earlier is still non-terminal — DescribeBackupJob reports CREATED, PENDING or RUNNING — and it only later reaches COMPLETED; StopBackupJob issued while it is non-terminal is accepted (200), moves the job through ABORTING to ABORTED and sets StatusMessage to the fixed text 'Backup job was stopped by user.' (no variable parts). Only once the job is terminal does AWS refuse a further StopBackupJob with HTTP 400 InvalidRequestException and the message 'Cannot update the backup job to ABORTING state' (fixed text), and a BackupJobId AWS never minted is refused HTTP 400 ResourceNotFoundException / 'BackupJob not found' (fixed text).

Emulator: the DescribeBackupJob issued immediately after a successful StartBackupJob (vault created, DynamoDB table created, backup.amazonaws.com-trusted role with AWSBackupServiceRolePolicyForBackup attached) reports State 'COMPLETED'. The job is settled synchronously by the start handler rather than recorded non-terminal and advanced, so ABORTING and ABORTED are unreachable states, StopBackupJob's acceptance path and its 'Backup job was stopped by user.' StatusMessage are unreachable, and the terminal-job refusal is the only answer StopBackupJob can ever give — including for a job the caller started one call earlier, which AWS would have stopped. Because the check aborts on that first state read, the downstream refusals this check also covers (the terminal-job InvalidRequestException 'Cannot update the backup job to ABORTING state' and the unknown-id ResourceNotFoundException 'BackupJob not found') were never exercised and must be verified with the same replay.

Why: a client can never cancel a backup job against this emulator. Start-then-abort flows, progress polling (PercentDone/BytesTransferred while RUNNING), and any code that waits for a job to leave a non-terminal state all see a job that was finished before it was observed; a stop request is answered with a client error for a job AWS would have aborted, and the recovery point the caller stopped the job to avoid is created anyway.

Fix: the StartBackupJob handler in the backup service and the backup-job state it writes (read by the DescribeBackupJob and StopBackupJob handlers) — record a started job in a non-terminal state and advance it to COMPLETED on a later tick, so DescribeBackupJob reports CREATED/PENDING/RUNNING first and StopBackupJob's non-terminal acceptance path settles the job ABORTED with StatusMessage 'Backup job was stopped by user.'; keep the terminal-job InvalidRequestException and the unknown-id ResourceNotFoundException wording for the cases AWS gives them.

Traces: backup__dynamodb__iam__sts.stop-backup-job-terminal-and-unknown-job-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (407/506 checks passed, bootstrap_signal false). Per-service line: backup__dynamodb__iam__sts 0/1 (0%) 1 failed. The check is marked neither ALREADY FILED nor OWNED.

backup__dynamodb__iam__sts.stop-backup-job-terminal-and-unknown-job-rejected — verdict 'mismatch':
  File "check_backup__dynamodb__iam__sts_stop_backup_job_terminal_and_unknown_job_rejected.py", line 173, in run
    assert first_state in _NON_TERMINAL, (
  AssertionError: expected the just-started job in one of ['ABORTING', 'CREATED', 'PENDING', 'RUNNING'], got 'COMPLETED'

Expected: the DescribeBackupJob issued directly after StartBackupJob reports a non-terminal State (CREATED/PENDING/RUNNING/ABORTING); StopBackupJob then answers 200 and the job settles State 'ABORTED' with StatusMessage 'Backup job was stopped by user.'; a repeat StopBackupJob on the now-terminal job is refused HTTP 400 InvalidRequestException 'Cannot update the backup job to ABORTING state' and leaves State 'ABORTED'; StopBackupJob for a BackupJobId never minted is refused HTTP 400 ResourceNotFoundException 'BackupJob not found'.
Observed: State 'COMPLETED' on the first read — the job was terminal before any stop could be attempted, so the whole stop path was unreachable and the two refusals above were never reached in this replay.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create an IAM role trusted by backup.amazonaws.com and attach arn:aws:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForBackup; create a backup vault; create a DynamoDB table (PAY_PER_REQUEST, single HASH key) and wait for table_exists.
3. Call backup StartBackupJob with that BackupVaultName, the table's TableArn and the role ARN; note the returned BackupJobId.
4. Immediately call backup DescribeBackupJob with that BackupJobId. Expect State in {CREATED, PENDING, RUNNING}; observe State 'COMPLETED'.
5. Call backup StopBackupJob with that BackupJobId while it should still be active. Expect HTTP 200 and an empty body, then DescribeBackupJob settling State 'ABORTED' with StatusMessage 'Backup job was stopped by user.'.
6. Call StopBackupJob again on the terminal job. Expect HTTP 400 InvalidRequestException 'Cannot update the backup job to ABORTING state' with State left 'ABORTED'.
7. Call StopBackupJob with a random UUID as BackupJobId. Expect HTTP 400 ResourceNotFoundException 'BackupJob not found'.
8. Replay the behavioral suite simparity-behavioral-aws-v1 and read the backup__dynamodb__iam__sts section.
