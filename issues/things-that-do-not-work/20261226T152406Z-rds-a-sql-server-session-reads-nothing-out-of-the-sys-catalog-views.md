Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.sqlserver-express-admin-login-identity-and-privilege-boundary rds.sqlserver-express-database-table-round-trip-visible-to-second-session rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.sqlserver-express-admin-login-identity-and-privilege-boundary|_connect_first#9|Timeout|time.sleep(2)
Issue-Key: rds.sqlserver-express-database-table-round-trip-visible-to-second-session|_connect_first#9|Timeout|time.sleep(2)
Issue-Key: rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies|_connect_first#12|TimeoutError|raise TimeoutError("the first login: the run budget ended first; not graded") from exc
Issue-Key: rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation|_connect_first#11|TimeoutError|raise TimeoutError("the first login: the run budget ended first; not graded") from exc
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: c10de5e3fecfedd1bf08ad75b036d28d66a20e37

# rds: a SQL Server session reads nothing out of the sys catalog views, so a client that asks the server about its own databases, settings or connection is refused error 208

> _Provenance: these are the four `sqlserver-express` replay keys of `20261226T152404Z-rds-no-native-engine-session-can-be-opened.md`, re-filed on their own so they are not recorded as working. The cause that report named for them — no TDS login ever completed on the published endpoint — was fixed: the endpoint now speaks the Tabular Data Stream protocol, a `pymssql` client logs in, and its `SET`, `USE`, `CREATE DATABASE` and `SELECT` statements are served (`services/service-com-amazonaws-rds-amazonrdsv19/src/state/data_plane/tds_wire.rs`). What these four checks now fail on is the layer behind the login, described below. The note on the original report about the code base having drifted applies here too._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: a session on a SQL Server DB instance's endpoint can read none of the server's own catalog views, and none of the server-property functions that report what the instance is.

AWS: a SQL Server session reads the state of its own server out of the `sys` catalog views and the server-property functions — `sys.databases` (one row per database, with `state_desc` `ONLINE` for a database that is up), `sys.configurations` (one row per `sp_configure` option, with `value_in_use` the value in force — which on Amazon RDS is what the instance's DB parameter group sets, so a dynamic parameter such as `max degree of parallelism` is observable there), `sys.dm_exec_connections` (one row per connection, whose `encrypt_option` says whether the session is encrypted), `SERVERPROPERTY('Edition')`, `IS_SRVROLEMEMBER('sysadmin')`. Recorded behavior reads each of them right after the login.

Emulator: the session is open and serves the statements of the instance's own storage, but the catalog views are not relations this server materialises, so a `SELECT` naming one is refused as a name the database does not define (error 208): `no such table: sys.databases`, `no such table: sys.configurations`, `no such table: sys.dm_exec_connections`. `SERVERPROPERTY` and `IS_SRVROLEMEMBER` are likewise not functions this server defines.

Why: a client cannot ask the server what it is. Every check that creates a database and then waits for it to come `ONLINE`, reads the value in force for a parameter the control plane set, or asks whether its own connection is encrypted, stops at the first such read — so the behavior behind it (the database round trip visible to a second session, the privilege boundary of the RDS master login, the dynamic parameter taking effect, the rollback and the unique-constraint violation) is not reached, even though the statements themselves are served.

Fix: the SQL Server session layer — the analogue of this crate's `pg_server` catalogs and `mysql_system_tables` for the other two wires. It must materialise the `sys` views a session reads from this emulator's own state (the instance's databases, the parameters its DB parameter group sets, the sessions open on the endpoint) before the statement that names one is planned, and answer the server-property functions from the instance's record, so what a client reads about the server is what the control plane holds.

## Evidence
Expected (AWS), rds.sqlserver-express-database-table-round-trip-visible-to-second-session: after `CREATE DATABASE [<name>]`, `SELECT state_desc FROM sys.databases WHERE name = N'<name>'` answers `ONLINE`.
Actual (emulator): ProgrammingError: (208, b'no such table: sys.databases…').

Expected (AWS), rds.sqlserver-express-admin-login-identity-and-privilege-boundary: `SELECT @@VERSION, CAST(SERVERPROPERTY('Edition') AS NVARCHAR(128)), IS_SRVROLEMEMBER('sysadmin'), (SELECT encrypt_option FROM sys.dm_exec_connections WHERE session_id = @@SPID)` answers the engine's banner, the edition, the master login's role membership and whether the session is encrypted.
Actual (emulator): ProgrammingError: (208, b'no such table: sys.dm_exec_connections…') — `@@VERSION` and `SUSER_SNAME()` are served; the rest are not.

Expected (AWS), rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies: `SELECT CAST(value_in_use AS INT) FROM sys.configurations WHERE name = N'max degree of parallelism'` answers the value the instance's DB parameter group sets.
Actual (emulator): ProgrammingError: (208, b'no such table: sys.configurations…').

The database names in those statements (`sim2real_db_<hex>`) are per-run values from the check; the requirement is that the views exist and report this emulator's own state.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. rds.CreateDBInstance(Engine='sqlserver-ex', LicenseModel='license-included', MasterUsername='sim2real', MasterUserPassword=<password>, a small orderable class, allocated storage, a DB subnet group); poll DescribeDBInstances until DBInstanceStatus='available'.
3. Read DBInstance.Endpoint.Address/.Port and log in with pymssql (database='master', encryption='require') — the login now succeeds.
4. Run `SELECT state_desc FROM sys.databases`, `SELECT value_in_use FROM sys.configurations`, `SELECT encrypt_option FROM sys.dm_exec_connections WHERE session_id = @@SPID` or `SELECT SERVERPROPERTY('Edition')` and observe error 208 for each.
5. Replay rds.sqlserver-express-admin-login-identity-and-privilege-boundary, rds.sqlserver-express-database-table-round-trip-visible-to-second-session, rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies and rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation.
