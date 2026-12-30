Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.clone-of-encrypted-cluster-without-kms-key-inherits-source-key rds.cluster-parameter-group-pgaudit-log-rejects-unknown-class rds.cluster-log-export-covers-member-and-instance-level-change-rejected rds.log-file-list-file-size-filter-keeps-files-at-least-that-size rds.log-file-list-pages-one-file-at-a-time-for-max-records-one rds.sqlserver-express-admin-login-identity-and-privilege-boundary rds.sqlserver-express-database-table-round-trip-visible-to-second-session rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.clone-of-encrypted-cluster-without-kms-key-inherits-source-key|run#23|AssertionError|assert isinstance(clone_group, str) and re.fullmatch(
Issue-Key: rds.cluster-parameter-group-pgaudit-log-rejects-unknown-class|_allowed#9|AssertionError|raise AssertionError(f"the {name!r} group lists no {_PARAM} parameter")
Issue-Key: rds.cluster-log-export-covers-member-and-instance-level-change-rejected|_wait_for#22|AssertionError|raise AssertionError(f"{label}: not reached in {limit_s:.0f}s, last read {seen!r}")
Issue-Key: rds.log-file-list-file-size-filter-keeps-files-at-least-that-size|_sized_listing#3|AssertionError|assert time.monotonic() < until, (
Issue-Key: rds.log-file-list-pages-one-file-at-a-time-for-max-records-one|run#5|AssertionError|assert len(names) >= 2, f"the instance lists {sorted(names)!r}; paging needs two files"
Issue-Key: rds.sqlserver-express-admin-login-identity-and-privilege-boundary|_rows#10|ProgrammingError|cur.execute(sql, params)
Issue-Key: rds.sqlserver-express-database-table-round-trip-visible-to-second-session|_rows#10|ProgrammingError|cur.execute(sql, params)
Issue-Key: rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies|_rows#13|ProgrammingError|cur.execute(sql, params)
Issue-Key: rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation|_rows#12|ProgrammingError|cur.execute(sql, params)
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: f4940c32886d758e921d6233495eb405705331a1

# rds: 5 causes — clone group id never minted, cluster parameter group carries no pgaudit.log, cluster log export never reaches members, one log file ever listed, SQL Server serves no system catalog views

> _Note: this issue was identified against the code base at commit `f4940c32886d758e921d6233495eb405705331a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RestoreDBClusterToPointInTime

## Description
Five distinct root causes in the rds surface, all grounded in failing behavioral checks of this suite. This bundle carries FIVE causes (Cause 1 of 5 .. Cause 5 of 5); all five must be closed before the issue is submitted, and each names its own failing check ids.

Cause 1 of 5: cloning never mints a clone group id.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) DBCluster.CloneGroupId is documented: 'The ID of the clone group with which the DB cluster is associated. For newly created clusters, the ID is typically null. If you clone a DB cluster when the ID is null, the operation populates the ID value for the source cluster and the clone because both clusters become part of the same clone group.' So RestoreDBClusterToPointInTime with RestoreType='copy-on-write' must populate CloneGroupId on BOTH the clone and the source, with the same value (recorded behavior: a lower-case UUID).
Emulator: the clone reads CloneGroupId=None and the source never acquires one; the restore otherwise succeeds and the clone reaches 'available'.
Why: a client cannot tell which clusters share copy-on-write storage, so clone-aware teardown and cost attribution read nothing.
Fix: the RestoreDBClusterToPointInTime handler's copy-on-write branch plus the DBCluster state record (mint one id, store it on source and clone) and the DBCluster serializer. Related open issue 20261217T020504Z-ec2-rds-6-net-new-causes-clone-group.md names the same symptom but its replay keys do not carry this check.
Traces: rds.clone-of-encrypted-cluster-without-kms-key-inherits-source-key.

Cause 2 of 5: a new Aurora PostgreSQL cluster parameter group lists no pgaudit.log parameter.
AWS: CreateDBClusterParameterGroup in the aurora-postgresql<version> family, then DescribeDBClusterParameters, lists pgaudit.log among the engine defaults with its documented statement classes in AllowedValues (role among them). Setting an unknown class is then refused HTTP 400 InvalidParameterValue with Message 'Invalid parameter value: <value> for: pgaudit.log allowed values are: <allowed-values>' — fixed text 'Invalid parameter value: ', ' for: ', ' allowed values are: '; variable parts: the rejected value from the request, the parameter name, and that parameter's AllowedValues from the engine defaults. Reference: AWS Aurora PostgreSQL pgaudit parameter reference.
Emulator: the created group lists no pgaudit.log parameter at all, so neither the allowed-value list nor the refusal can be reached.
Why: audit configuration is impossible — a client cannot read, validate or set pgaudit.log, and the documented refusal for a bad statement class never fires.
Fix: the engine-default cluster parameter catalogue for the aurora-postgresql families in the rds crate (add pgaudit.log with its allowed values), plus the ModifyDBClusterParameterGroup allowed-value validation that words the refusal.
Traces: rds.cluster-parameter-group-pgaudit-log-rejects-unknown-class.

Cause 3 of 5: a cluster-level CloudWatch log export never reaches the cluster's member instances.
AWS: Smithy ModifyDBCluster takes CloudwatchLogsExportConfiguration; an Aurora cluster's EnabledCloudwatchLogsExports covers every member, so DescribeDBInstances for a member reports the cluster's export set once the instance is back to 'available' (and an instance-level change of a cluster-owned export is refused).
Emulator: the member instance never reports the cluster's export — the check's poll for 'member available with the cluster's export' exhausts its 60 s budget, with the member read showing an envelope that carries no EnabledCloudwatchLogsExports at all.
Why: a client that verifies logging coverage per instance (compliance checks, log-destination wiring) never sees the export it enabled on the cluster, and the instance-level refusal that follows from cluster ownership is unreachable.
Fix: ModifyDBCluster's CloudwatchLogsExportConfiguration application to member-instance state, and the DBInstance serializer's EnabledCloudwatchLogsExports projection.
Traces: rds.cluster-log-export-covers-member-and-instance-level-change-rejected.

Cause 4 of 5: DescribeDBLogFiles lists exactly one log file forever, so neither FileSize filtering nor MaxRecords paging can be exercised.
AWS: Smithy DescribeDBLogFiles is paginated (inputToken Marker / outputToken Marker / items DescribeDBLogFiles / pageSize MaxRecords) and takes FilenameContains, FileLastWritten and FileSize filters. A running PostgreSQL instance publishes a SET of log files (the current error/postgresql.log plus the rotated ones), of differing nonzero Size, so FileSize=<n> keeps every file of at least n bytes and MaxRecords=1 pages them one at a time.
Emulator: the instance lists a single entry for its whole life — [{'LogFileName': 'error/postgresql.log', 'LastWritten': ..., 'Size': 176}] — so no two files ever hold different nonzero sizes and a listing can never be paged.
Why: log-collection clients that page the listing or filter by size get a degenerate answer; the FileSize boundary semantics (keep == n, drop < n, empty above every file) are unobservable.
Fix: the DB log-file inventory in the rds state (publish the engine's rotated log set with real sizes) and the DescribeDBLogFiles handler's FileSize/MaxRecords paging.
Traces: rds.log-file-list-file-size-filter-keeps-files-at-least-that-size, rds.log-file-list-pages-one-file-at-a-time-for-max-records-one.

Cause 5 of 5: the SQL Server Express data plane serves no system catalog views — the engine answers a SQLite 'no such table' error through the TDS error channel.
AWS: a sqlserver-ex DB instance accepts TDS sessions against a SQL Server engine whose system catalog is present: sys.databases, sys.configurations and sys.dm_exec_connections are all queryable by the master user (sys.dm_exec_connections requires VIEW SERVER STATE, which the RDS master login holds).
Emulator: every such query fails with pymssql ProgrammingError (208, "no such table: sys.databases" / "no such table: sys.configurations" / "no such table: sys.dm_exec_connections") wrapped in 'DB-Lib error message 20018, severity 16: General SQL Server error' — the served backend is not SQL Server and surfaces a foreign engine's 'no such table' text under SQL Server error 208.
Why: nothing about a SQL Server instance can be verified from a session: database inventory, dynamic parameter values, session identity and the privilege boundary all read as missing tables, and the error text is not SQL Server's ('Invalid object name ...').
Fix: the sqlserver engine backing the rds data plane — expose the system catalog views the engine must serve (and word object-not-found as SQL Server does) in the served-engine component.
Traces: rds.sqlserver-express-admin-login-identity-and-privilege-boundary, rds.sqlserver-express-database-table-round-trip-visible-to-second-session, rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies, rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation.

## Evidence
Behavioral suite replay against the emulator built from this checkout (783/887 passed). Verbatim failures:

Cause 1 — "AssertionError: the clone's clone group id None is not a lower-case UUID" after restore_db_cluster_to_point_in_time(RestoreType='copy-on-write', UseLatestRestorableTime=True); the check then also polls the SOURCE for a CloneGroupId and never sees one.

Cause 2 — "AssertionError: the 'sim2real-pgaudit-cpg-<id>' group lists no pgaudit.log parameter", raised while collecting the parameter's AllowedValues from DescribeDBClusterParameters on a freshly created group in the default aurora-postgresql family.

Cause 3 — "AssertionError: member <instance-id> available with the cluster's export: not reached in 60s, last read {'DBInstanceIdentifier': ..., 'DBInstanceClass': 'db.serverless', 'Engine': 'aurora-mysql', 'DBInstanceStatus': 'available', ... }" — the member envelope carries no EnabledCloudwatchLogsExports.

Cause 4 — "AssertionError: no two log files of the instance hold different nonzero sizes: [{'LogFileName': 'error/postgresql.log', 'LastWritten': 1798597009816, 'Size': 176}]" and "AssertionError: the instance lists ['error/postgresql.log']; paging needs two files".

Cause 5 — pymssql.exceptions.ProgrammingError: (208, b'no such table: sys.dm_exec_connectionsDB-Lib error message 20018, severity 16:\nGeneral SQL Server error: Check messages from the SQL Server\n'); same with b'no such table: sys.databases' (two checks) and b'no such table: sys.configurations'.

## Steps to Reproduce
1. git_clone this repo and boot the emulator from the checkout.
2. Replay the behavioral suite (run_behavioral_suite), or replay the checks listed in trace_ids.
3. Cause 1: create an encrypted Aurora cluster with a writer, then RestoreDBClusterToPointInTime(RestoreType='copy-on-write', UseLatestRestorableTime=True); read CloneGroupId on the clone and on the source.
4. Cause 2: CreateDBClusterParameterGroup in the default aurora-postgresql family, then DescribeDBClusterParameters and look for pgaudit.log; then ModifyDBClusterParameterGroup with pgaudit.log='roles' and compare the refusal.
5. Cause 3: create an aurora-mysql cluster with a member, ModifyDBCluster with CloudwatchLogsExportConfiguration enabling a log type, then poll DescribeDBInstances for the member's EnabledCloudwatchLogsExports.
6. Cause 4: create a postgres DB instance, wait for 'available', then call DescribeDBLogFiles (unfiltered, with FileSize=<n>, and with MaxRecords=1).
7. Cause 5: create a sqlserver-ex DB instance, open a TDS session as the master user and run 'SELECT ... FROM sys.databases' (or sys.configurations / sys.dm_exec_connections).
