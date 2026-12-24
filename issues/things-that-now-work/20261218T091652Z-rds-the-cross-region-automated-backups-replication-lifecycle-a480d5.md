Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.cross-region-automated-backups-replication-start-list-stop
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 9247e7ce8dec90ba88ddb777007659c9dd14b74e

# rds: the cross-Region automated-backups replication lifecycle still never settles — Start/list/Stop/Delete reaches no verdict

> _Note: this issue was identified against the code base at commit `9247e7ce8dec90ba88ddb777007659c9dd14b74e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDBInstanceAutomatedBackupsReplication

## Description
ONE net-new root cause, grounded in one failing behavioral check of simparity-behavioral-aws-v1 reported under the `### rds` heading. The check is blocked by no unimplemented scaffold stub and the replay reports it OWNED by no open issue (no open issue carries its replay key).

Cause 1 of 1: the cross-Region automated-backups replication lifecycle — create an unencrypted instance, StartDBInstanceAutomatedBackupsReplication from a second Region, read the replicated backup there, see the source list then empty its replication, refuse a second Stop, delete the retained backup — never reaches a verdict: the check is still polling when its process is killed at its 60 s budget, so not one of those steps is observed to settle.

AWS: Smithy (com.amazonaws.rds#AmazonRDSv19, awsQuery). StartDBInstanceAutomatedBackupsReplication takes required SourceDBInstanceArn plus BackupRetentionPeriod/KmsKeyId/PreSignedUrl/Tags and returns DBInstanceAutomatedBackup; it models DBInstanceNotFoundFault (client, HTTP 404, awsQueryError DBInstanceNotFound), InvalidDBInstanceStateFault (400, InvalidDBInstanceState), InvalidDBInstanceAutomatedBackupStateFault (400), DBInstanceAutomatedBackupQuotaExceededFault (400), KMSKeyNotAccessibleFault (400) and StorageTypeNotSupportedFault (400). DescribeDBInstanceAutomatedBackups models DBInstanceAutomatedBackupNotFoundFault (404). The Smithy doc of DBInstanceAutomatedBackup.Status lists active / retained / creating; the replication statuses themselves are recorded behavior only: Start answers a backup whose Status is 'pending' or 'replicating', whose DBInstanceArn and DbiResourceId are the source instance's, whose Region is the SOURCE Region, whose BackupRetentionPeriod is the requested one and whose ARN has the destination-Region auto-backup form; the backup then reaches Status 'replicating' and is readable by ARN in the destination Region; the source instance lists exactly that replication in DBInstanceAutomatedBackupsReplications until Stop empties it; a second Stop is refused InvalidDBInstanceState; the stopped backup survives Stop and reads DBInstanceAutomatedBackupNotFound only after DeleteDBInstanceAutomatedBackup. Every one of those transitions settles in bounded time.

Emulator: the replay reports exactly 'the check timed out: its process outlived its 60s budget and was killed'. Every wait in this scenario exits as soon as its condition holds — there are no fixed sleeps — so the kill means a stage never converged and no assertion was graded: neither the Start response's shape, nor the destination read, nor the source's replication list, nor the second Stop's refusal. Hypothesis: either the source instance never reaches DBInstanceStatus 'available', or the replicated backup never leaves its initial status / is not visible to a client in the destination Region, so a poll loop never finishes.

Why: a client that replicates an instance's automated backups to a second Region and waits on the documented states — source 'available', backup 'replicating', the source's replication list filling then emptying, the backup disappearing after DeleteDBInstanceAutomatedBackup — observes none of them and hangs. Its disaster-recovery setup can be neither confirmed nor torn down, and the refusal AWS gives for a second Stop is never seen.

Fix: the cross-Region automated-backup lifecycle behind StartDBInstanceAutomatedBackupsReplication / StopDBInstanceAutomatedBackupsReplication / DescribeDBInstanceAutomatedBackups / DeleteDBInstanceAutomatedBackup — the state machine that advances a replicated backup to 'replicating' and makes it readable from the destination Region, the projection of DBInstanceAutomatedBackupsReplications onto the source instance, and the DB-instance lifecycle that must reach 'available' first.

Related open issues that do NOT cover this check (neither carries its replay key, so the replay still reports it unowned): 20261218T061502Z-rds-the-cross-region-automated-backups-replication-lifecycle.md describes the same symptom from an earlier commit and 20261217T020504Z-rds-6-net-new-refusal-causes-the-non.md covers only the negative Stop case and the absent-source refusal. This filing re-binds the failing check id so a fixer re-replays it before closing.

Traces: rds.cross-region-automated-backups-replication-start-list-stop (killed at its 60 s budget, no assertion reached).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 721/842 passed (85.6%), 100 mismatched, 21 errored, bootstrap_signal false. rds: 437/499 passed.

[mismatch] rds.cross-region-automated-backups-replication-start-list-stop
  Error: the check timed out: its process outlived its 60s budget and was killed

EXPECTED (AWS): the source instance reaches DBInstanceStatus 'available' with DBInstanceAutomatedBackupsReplications == []; StartDBInstanceAutomatedBackupsReplication in the second Region returns a DBInstanceAutomatedBackup with Status in {pending, replicating}, Region = the SOURCE Region, DBInstanceArn/DbiResourceId = the source's, BackupRetentionPeriod = the requested value, and an auto-backup ARN of the destination-Region form arn:aws:rds:<destination>:<account>:auto-backup:ab-<id>; the backup reaches Status 'replicating' and is readable once by that ARN in the destination Region; the source lists that replication ARN and empties it after Stop; a second Stop is refused InvalidDBInstanceState; the retained backup reads DBInstanceAutomatedBackupNotFound only after DeleteDBInstanceAutomatedBackup.
ACTUAL (emulator): the scenario was still polling one of those states when its process was killed, so no Start/read/Stop/Delete behavior was graded at all. The check uses only condition-bounded waits (poll with 2 s→30 s backoff, no fixed sleep), so the budget kill is convergence, not the check's own pacing.

Model grounding — smithy_query query="operation" operation="StartDBInstanceAutomatedBackupsReplication" and query="doc" shape="DBInstanceAutomatedBackup" member="Status" on services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json (errors and status vocabulary as quoted above).

## Steps to Reproduce
1. git_clone, build and boot the emulator from this checkout, then replay simparity-behavioral-aws-v1 (or the single check rds.cross-region-automated-backups-replication-start-list-stop).
2. CreateDBSubnetGroup over the run's subnets, then CreateDBInstance (Engine=postgres, DBInstanceClass=db.t4g.micro, AllocatedStorage=20, StorageType=gp2, StorageEncrypted=false, MultiAZ=false, BackupRetentionPeriod=1) and poll DescribeDBInstances until DBInstanceStatus is 'available' — note how long this takes.
3. With an RDS client in a second Region (us-east-1, or us-west-2 when the run is in us-east-1), call StartDBInstanceAutomatedBackupsReplication(SourceDBInstanceArn=<instance arn>, BackupRetentionPeriod=3) and check the response: Status pending|replicating, Region = source Region, DBInstanceArn/DbiResourceId = source's, ARN of the destination-Region auto-backup form.
4. Poll DescribeDBInstanceAutomatedBackups(DBInstanceAutomatedBackupsArn=<returned arn>) in that Region until Status is 'replicating', and DescribeDBInstances on the source until DBInstanceAutomatedBackupsReplications lists that ARN. Record which of these never converges — that is the stage the budget kill hides.
5. StopDBInstanceAutomatedBackupsReplication(SourceDBInstanceArn=<instance arn>), poll until the source's replication list is empty, call Stop a second time (expect InvalidDBInstanceState), then DeleteDBInstanceAutomatedBackup and poll until the backup reads DBInstanceAutomatedBackupNotFound.
6. Re-replay rds.cross-region-automated-backups-replication-start-list-stop and confirm it completes within its budget and passes.
