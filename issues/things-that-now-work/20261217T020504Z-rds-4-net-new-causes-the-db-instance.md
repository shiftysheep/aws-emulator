Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer rds.point-in-time-restore-data-query-round-trip rds.mysql-autocommit-off-update-without-start-transaction-is-undone-by-rollback rds.cross-region-automated-backups-replication-start-list-stop rds.cloudwatch-logs-export-delivers-only-while-enabled
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer|run#24|AssertionError|assert host.startswith(f"{ident}."), f"endpoint name {host!r} does not begin with the identifier label"
Issue-Key: rds.point-in-time-restore-data-query-round-trip|run#30|AssertionError|assert early_msg == expected_early, (
Issue-Key: rds.mysql-autocommit-off-update-without-start-transaction-is-undone-by-rollback|run#51|AssertionError|assert own_kept == "committed", f"under autocommit=1 ROLLBACK left {own_kept!r}, expected 'committed'"
Issue-Key: rds.cloudwatch-logs-export-delivers-only-while-enabled|run#27|Timeout|conn.close()
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: ac99f90b8f7e21ade2b771a3e552926632cf4b6c

# rds: 4 net-new causes — the DB instance endpoint is published as 127.0.0.1, the PITR earliest-restorable bound ignores the retention period, a MySQL ROLLBACK undoes an autocommitted UPDATE, and two long-running control flows never settle

> _Note: this issue was identified against the code base at commit `ac99f90b8f7e21ade2b771a3e552926632cf4b6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
Four net-new root causes spanning endpoint publication, point-in-time-restore bounds, the MySQL data plane and two flows that never reach a verdict.

Cause 1 of 4: DBInstance.Endpoint.Address is a bare loopback IP rather than a DNS name.
AWS: recorded behavior only — DBInstance.Endpoint.Address is a DNS name whose leading label is the DBInstanceIdentifier, followed by an account-scoped label, the region and the rds domain. A publicly accessible instance's name resolves to a private address inside the VPC and a public one outside, and has no AAAA answer.
Emulator: Endpoint.Address is '127.0.0.1' — not a name at all, so it does not begin with the identifier label and nothing about it can be resolved or split-horizon tested.
Why: every client that resolves the endpoint, applies a split-horizon expectation, or validates a TLS name against it is broken; a loopback literal is also indistinguishable between instances. (Open issues 20261105T090000Z-rds-a-db-instance-publishes-the-listeners-port-not-the-requested-port and 20261123T132332Z-rds-a-served-engine-s-dbinstance-endpoint-address describe this publication family from other checks; neither owns this check's replay key.)
Fix: the DBInstance endpoint serializer/state that builds Endpoint.Address, and the name publication behind it.
Traces: rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer.

Cause 2 of 4: the point-in-time-restore lower bound is computed as LatestRestorableTime, not LatestRestorableTime minus the retention period.
AWS: recorded behavior only — restoring to a time before the window is refused with 'The specified instance cannot be restored to a time earlier than <lower-bound> because its backup retention period is set to <n> days.' The fixed text is 'The specified instance cannot be restored to a time earlier than ' and ' because its backup retention period is set to ' / ' days.'; the lower bound is LatestRestorableTime minus the instance's BackupRetentionPeriod in days, and <n> is that retention period.
Emulator: the message names a lower bound equal to the instance's LatestRestorableTime (same day), while still claiming a retention period of 1 day — so the stated bound contradicts the stated retention.
Why: the bound in the message is what a client uses to pick a legal RestoreToTime. Naming today's timestamp while declaring a one-day retention makes the whole restorable window unreachable and the message self-inconsistent.
Fix: the RestoreDBInstanceToPointInTime handler's window computation and its refusal message.
Traces: rds.point-in-time-restore-data-query-round-trip.

Cause 3 of 4: under MySQL autocommit=1, an explicit ROLLBACK undoes an already-committed UPDATE.
AWS: recorded behavior only — on an RDS MySQL instance with autocommit=1 and no START TRANSACTION, each UPDATE commits on its own; a following ROLLBACK is a no-op and the row keeps the updated value.
Emulator: after the ROLLBACK the row reads its pre-update value — the autocommitted write was reverted.
Why: this is the default transaction mode of MySQL. A client whose writes are autocommitted loses them whenever anything later issues a ROLLBACK, which is silent data loss rather than a protocol error.
Fix: the MySQL engine's transaction handling in the served data plane — a ROLLBACK must not span statements that already committed under autocommit.
Traces: rds.mysql-autocommit-off-update-without-start-transaction-is-undone-by-rollback.

Cause 4 of 4: two long-running RDS flows never settle, so they are killed at the per-check cap and reach no verdict.
AWS: recorded behavior only — both flows complete against AWS. The cross-Region automated-backups flow is Start in a second Region, the replicated backup reaching Status 'replicating' and being listed there, the source listing the replication, Stop emptying it and the retained backup deleting to not found. The CloudWatch log-export flow is an instance whose log export is enabled, a statement executed on the engine, the marker delivered to /aws/rds/instance/<id>/postgresql, then export disabled and delivery stopping.
Emulator: each check is killed at its budget with no assertion having fired — the flow never advances to a state the client can observe, so no step can be graded.
Why: a client driving either flow waits indefinitely on a state the emulator never publishes; from outside, the operation simply never finishes. (Open issues 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to and 20261215T180538Z-pi-a-pi-enabled-rds-db-instance-is record the same 'never settles' shape on other RDS chains; neither owns these replay keys.)
Fix: whichever of the DBInstanceAutomatedBackupsReplication state machine and the CloudWatch log-delivery pipeline stalls — each must advance its resource to the terminal state its own describe surface reports.
Traces: rds.cross-region-automated-backups-replication-start-list-stop, rds.cloudwatch-logs-export-delivers-only-while-enabled.

## Evidence
rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer — AssertionError: endpoint name '127.0.0.1' does not begin with the identifier label.

rds.point-in-time-restore-data-query-round-trip — AssertionError: the refusal must state the window's lower bound (LatestRestorableTime minus the 1-day retention) and attribute it to the retention period; expected 'The specified instance cannot be restored to a time earlier than 2026-12-16T01:30:40Z because its backup retention period is set to 1 days.', got 'The specified instance cannot be restored to a time earlier than 2026-12-17T01:29:56Z because its backup retention period is set to 1 days.' (the two timestamps are a day apart — the emulator used LatestRestorableTime itself as the bound).

rds.mysql-autocommit-off-update-without-start-transaction-is-undone-by-rollback — AssertionError: under autocommit=1 ROLLBACK left 'original', expected 'committed'.

rds.cross-region-automated-backups-replication-start-list-stop — Error: the check timed out: its process outlived its 60s budget and was killed.
rds.cloudwatch-logs-export-delivers-only-while-enabled — Error: Check timed out after 60.0s.

## Steps to Reproduce
1. Create a publicly accessible DB instance and read DescribeDBInstances — Endpoint.Address is '127.0.0.1' instead of '<DBInstanceIdentifier>.<...>.<region>.rds.amazonaws.com'.
2. Create a DB instance with BackupRetentionPeriod=1, wait for a LatestRestorableTime, then RestoreDBInstanceToPointInTime with a RestoreToTime before the window and compare the lower bound the refusal names with LatestRestorableTime minus 1 day.
3. On a served MySQL instance: SET autocommit=1; UPDATE a row; ROLLBACK; SELECT the row — it reads its pre-update value.
4. Drive StartDBInstanceAutomatedBackupsReplication in a second Region and poll the replicated backup for Status 'replicating'; separately, enable a CloudWatch log export, execute a marker statement and poll FilterLogEvents — neither flow ever reaches the state it must.

## Resolution

Cause 2 (the point-in-time-restore lower bound) and cause 3 (the MySQL autocommit ROLLBACK) are
fixed; cause 4's cross-Region automated-backups flow replays green. The two causes that are NOT
fixed are re-filed as their own open report,
`issues/things-that-do-not-work/20261224T061500Z-rds-2-causes-the-db-instance-endpoint-is-one-loopback-address.md`,
so they are not recorded as working; what this fix established about each is below.

* **Cause 2 — fixed.** The window a point-in-time restore may target now reaches the retention
  period back from the published recovery point and nothing else: `LatestRestorableTime` minus
  `BackupRetentionPeriod` days, whatever the instance's own age
  (`crate::state::DbInstanceRecord::restorable_window`). It used to be clamped at
  `InstanceCreateTime`, so a freshly created instance refused an earlier instant with its own
  creation instant while naming the retention period beside it. The span a backup HOLDS data from
  is the separate reading (`covered_backup_window`), which is what `DBInstanceAutomatedBackup`'s
  `RestoreWindow` reports and which still reaches back no further than the instance. An instant
  inside the window that the backup holds nothing older than is now restored from the OLDEST point
  the backup holds — the data the instance came up with, recorded when its engine opened — instead
  of being refused with that point's instant. Covered by
  `tests/all/point_in_time_restore_window.rs`.
* **Cause 3 — fixed.** `SET autocommit = 1` now ends the transaction a MySQL session with the mode
  off had open by COMMITTING it, which is the implicit commit MySQL documents for that statement,
  and a session-scoped assignment written as `SET @@SESSION.<name> = …` is recorded under the
  variable's own name. So a `ROLLBACK` after it undoes nothing. Covered by
  `tests/all/mysql_autocommit_rollback.rs`.
* **Cause 1 — NOT fixed, blocked.** `Endpoint.Address` cannot be the DNS form Amazon RDS gives the
  instance while the emulator serves that instance's engine wire. The core binds every resource
  listener on the ONE operator-chosen interface (`vendor/server/src/listeners.rs`), so there is a
  single dialable host for every instance's plane, and the published pair has to be an address the
  caller can route to — the rule established in
  `issues/things-that-now-work/20261206T000000Z-rds-the-published-db-instance-endpoint-is-unreachable-from-the-replay-clients-sql-session.md`.
  Publishing the minted name instead is exactly the state recorded in
  `issues/things-that-do-not-work/20261221T125233Z-rds-every-db-instance-and-db-proxy-endpoint.md`,
  where 86 recorded data-plane units are refused before any traffic because the published host is
  not one of the emulator's own hosts. The same single host is why this report's follow-on
  assertion (a restore must publish an address of its own, not the source's) cannot be met either:
  two instances' planes differ only in the port the core assigned them. Either the core lets a
  service open a resource listener on a per-resource address and report it back, or this check and
  the 86 above cannot both be served.
* **Cause 4 — half fixed.** `rds.cross-region-automated-backups-replication-start-list-stop`
  replays green. The CloudWatch log-export flow still times out; its recorded failure is at the
  client's own `conn.close()`, and nothing in the delivery path reproduces it in process: the
  engine's lines reach `/aws/rds/instance/<id>/<log type>` and stop when the type is disabled
  (`core/router/tests/all/rds_instance_log_export_starts_and_stops_with_the_log_type.rs`, which
  passes), and a closing client is answered with the orderly end of its connection, `close_notify`
  included (`tests/all/engine_session_close.rs`). No divergence was identified, so nothing was
  changed for it.
