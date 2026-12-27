Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.oracle-admin-user-contract rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1 rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted rds.oracle-rollback-unique-constraint-and-dynamic-parameter-apply rds.sqlserver-express-admin-login-identity-and-privilege-boundary rds.sqlserver-express-database-table-round-trip-visible-to-second-session rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.oracle-admin-user-contract|run#15|AssertionError|assert (code, message) == (1017, expected), (
Issue-Key: rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1|_connect#22|AssertionError|raise AssertionError(f"no SQL connection to the instance endpoint: {exc}") from exc
Issue-Key: rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted|_connect#22|AssertionError|raise AssertionError(f"no SQL connection to the instance endpoint: {exc}") from exc
Issue-Key: rds.oracle-rollback-unique-constraint-and-dynamic-parameter-apply|_connect_first#18|TimeoutError|raise TimeoutError("first admin login: the run budget ended first; not graded") from exc
Issue-Key: rds.sqlserver-express-admin-login-identity-and-privilege-boundary|_connect_first#9|Timeout|time.sleep(2)
Issue-Key: rds.sqlserver-express-database-table-round-trip-visible-to-second-session|_connect_first#9|Timeout|time.sleep(2)
Issue-Key: rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies|_connect_first#12|TimeoutError|raise TimeoutError("the first login: the run budget ended first; not graded") from exc
Issue-Key: rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation|_connect_first#11|TimeoutError|raise TimeoutError("the first login: the run budget ended first; not graded") from exc
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: c10de5e3fecfedd1bf08ad75b036d28d66a20e37

# rds: no native engine session can be opened on a served DB instance endpoint — the Oracle listener closes every logon (and never answers ORA-01017) and the SQL Server (sqlserver-ex) endpoint never completes a TDS login (2 causes)

> _Note: this issue was identified against the code base at commit `c10de5e3fecfedd1bf08ad75b036d28d66a20e37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
2 net-new root causes, both in the native (engine-protocol) data plane the emulator publishes in DBInstance.Endpoint. The endpoint host itself is now accepted by the harness (it is one of the emulator's own hosts), so these are no longer the endpoint-publication defect described in the open issues 20261109T225353Z-rds-an-oracle-db-instance-publishes-endpoint-address.md and 20261218T201932Z-rds-an-oracle-db-instance-created-with-a.md, nor the resolved 20261217T130249Z-rds-an-oracle-cdb-instance-and-its-tenant.md — those are named here rather than assumed to cover this; the suite marks none of the checks below as owned. What fails now is the engine protocol spoken at that address.

Cause 1 of 2: an Oracle DB instance's endpoint accepts the TCP connection and then closes it during logon, so no Oracle session is ever established and a wrong password is not refused with ORA-01017.
AWS: Smithy (com.amazonaws.rds#AmazonRDSv19) returns DBInstance.Endpoint of shape com.amazonaws.rds#Endpoint, documented as "represents the information you need to connect to an Amazon RDS DB instance", with Address = "Specifies the DNS address of the DB instance" and Port = "Specifies the port that the database engine is listening on". On AWS a client that reads Address:Port reaches a live Oracle TNS listener (1521 by default) and the server itself answers the logon: the correct master credentials open a session, and an incorrect password is refused by the SERVER with ORA-01017, whose fixed message text is "ORA-01017: invalid username/password; logon denied" (error code 1017; a thin client may append its own Help: line after it). Everything after that — ALTER SYSTEM refused ORA-01031 "insufficient privileges", v$version naming the described engine version, a CharacterSetName actually governing stored bytes (JA16EUCTILDE storing U+FF5E as EUC A1C1, EL8MSWIN1253 storing Greek one byte per letter), ORA-00001 on a duplicate primary key — is recorded behavior reachable only through such a session.
Emulator: every oracledb logon against the published Address:Port is terminated by the server mid-handshake. The client reports code 0 with "DPY-6005: cannot connect to database (CONNECTION_ID=<per-run id>). DPY-4011: the database or network closed the connection" — i.e. the connection is accepted and then closed rather than authenticated. This happens for a wrong password (where AWS sends ORA-01017), for the correct password on the default ORCL service (where AWS opens a session; the retry loop exhausts its whole budget), and for instances whose DBName/service name is a non-default value such as KANADB or GREEKDB. The CONNECTION_ID in the message is a per-run client value and no part of any requirement.
Why: a client doing exactly what AWS documents — read Endpoint.Address/Endpoint.Port and connect — can never log in, so no Oracle behavior at all is observable; and because the refusal arrives as a transport close rather than as a server error, a client cannot distinguish bad credentials (ORA-01017, permanent, do not retry) from a listener that is not up yet (retry), which is precisely the branch every Oracle driver and connection pool keys on.
Fix: the Oracle data-plane listener behind the DB-instance endpoint for the oracle-* engines — it must complete the TNS/logon handshake for the master user instead of closing the socket, and must answer a bad password with the server-sent ORA-01017 error rather than a connection reset.
Traces: rds.oracle-admin-user-contract (wrong password answered with a closed connection instead of ORA-01017), rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1 and rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted (no SQL connection to the instance endpoint: DPY-6005/DPY-4011), rds.oracle-rollback-unique-constraint-and-dynamic-parameter-apply (the first admin login never succeeds and the check's login budget is exhausted — corroborating the same cause).

Cause 2 of 2: a SQL Server Express DB instance that reports DBInstanceStatus 'available' never completes a TDS login on its published endpoint.
AWS: the same Endpoint contract applies to the sqlserver-* engines (Port 1433 by default): once DescribeDBInstances reports 'available', a TDS client connecting to Address:Port with the master login and database 'master' authenticates, and the server answers an invalid login with error number 18456 ("Login failed for user '<user>'."), which is how a client tells a credential refusal from a listener that is not answering yet. Recorded behavior reached through such a session: SELECT SUSER_SNAME()/@@VERSION identity and the privilege boundary of the RDS master login, a CREATE DATABASE/CREATE TABLE/INSERT round trip visible to a second session, a managed-secret login plus a dynamic parameter ('max degree of parallelism') taking effect, and ROLLBACK plus a unique-constraint violation.
Emulator: no login ever completes. Two checks reach the TDS login stage and spend their entire login budget there without a successful connection and without the server-sent 18456 that would end the retry loop; the other two are killed at the runner's 60 s budget while still in the same create-then-login sequence. No sqlserver-express data-plane check in the suite obtains a session.
Why: every SQL Server data-plane behavior is unreachable, and a client that must distinguish "wrong password" (18456, permanent) from "listener not up yet" (retry) gets neither signal — it simply waits out its timeout, exactly as the harness did.
Fix: the data-plane listener for the sqlserver-* engines behind the DB-instance endpoint — a TDS endpoint must answer on the published Address:Port once the instance is 'available', complete the login for the master user (and for the managed-secret credentials), and refuse a bad login with server error 18456.
Traces: rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies and rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation (the first login never succeeds within the login budget), rds.sqlserver-express-admin-login-identity-and-privilege-boundary and rds.sqlserver-express-database-table-round-trip-visible-to-second-session (killed at the 60 s budget in the same create-then-login sequence).

## Evidence
Cause 1 — Oracle.
  Expected (AWS), rds.oracle-admin-user-contract: connecting to the published Endpoint.Address:Port with the master user and a WRONG password raises an Oracle server error with code 1017 and message 'ORA-01017: invalid username/password; logon denied' (plus the driver's Help: line).
  Actual (emulator): AssertionError: a wrong password must be refused as ORA-01017 with its exact message; got (0, 'DPY-6005: cannot connect to database (CONNECTION_ID=6Cl++46wxVNsOmftjj6nKA==).\nDPY-4011: the database or network closed the connection\nHelp: https://python-oracledb.readthedocs.io/en/latest/user_guide/troubleshooting.html#dpy-4011') — error code 0 and a transport close, not a server-sent ORA-01017.
  Expected (AWS), rds.oracle-ja16euctilde-... and rds.oracle-unsupported-character-set-...: the correct master credentials open a session on the published endpoint so the database's CharacterSetName can be exercised.
  Actual (emulator): AssertionError: no SQL connection to the instance endpoint: DPY-6005: cannot connect to database (CONNECTION_ID=QTkSQDkQtQQh9L4LYL/A4w==). / DPY-4011: the database or network closed the connection (identically for the EL8MSWIN1253 instance, CONNECTION_ID=GKKs7A8W61uaVSVXo4gRPA==). The CONNECTION_ID values are per-run and not part of the requirement.
  Corroboration, rds.oracle-rollback-unique-constraint-and-dynamic-parameter-apply: the first admin login on the default ORCL service with the CORRECT password never succeeds — the check's _connect_first retry loop (which fails fast only on a server-sent ORA-01017) runs to the end of its budget: TimeoutError: first admin login: the run budget ended first.

Cause 2 — SQL Server Express.
  Expected (AWS): after DBInstanceStatus='available', pymssql.connect(server=Endpoint.Address, port=Endpoint.Port, user=<master>, password=<master password>, database='master', encryption='require') returns a connection; an invalid login is refused by the server with number 18456.
  Actual (emulator):
    rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies -> TimeoutError: the first login: the run budget ended first (the retry loop exits only on a server-sent 18456 or at the deadline; neither a successful login nor an 18456 ever arrived).
    rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation -> TimeoutError: the first login: the run budget ended first (same loop, database 'master').
    rds.sqlserver-express-admin-login-identity-and-privilege-boundary -> Check timed out after 60.0s.
    rds.sqlserver-express-database-table-round-trip-visible-to-second-session -> Check timed out after 60.0s.
  4 of 4 sqlserver-express data-plane checks fail; none obtains a session.

## Steps to Reproduce
Cause 1 (Oracle):
1. Build and boot the emulator from this checkout.
2. rds.CreateDBInstance(Engine='oracle-se2', LicenseModel='license-included', DBName='ORCL', MasterUsername='sim2real', MasterUserPassword=<password>, an orderable db.t3/db.m5 class, allocated storage, a DB subnet group); poll DescribeDBInstances until DBInstanceStatus='available'.
3. Read DBInstance.Endpoint.Address and .Port and open an oracledb thin connection to them as the master user with the CORRECT password and service_name='ORCL': observe DPY-6005/DPY-4011 — the server closes the connection instead of completing the logon.
4. Repeat with a WRONG password: observe the same transport close (client code 0) instead of the server-sent ORA-01017 'invalid username/password; logon denied'.
5. Repeat step 2 with CharacterSetName='JA16EUCTILDE' (DBName 'KANADB') or 'EL8MSWIN1253' (DBName 'GREEKDB') and observe the same closed connection.
6. Replay rds.oracle-admin-user-contract, rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1, rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted and rds.oracle-rollback-unique-constraint-and-dynamic-parameter-apply.

Cause 2 (SQL Server Express):
1. rds.CreateDBInstance(Engine='sqlserver-ex', LicenseModel='license-included', MasterUsername='sim2real', MasterUserPassword=<password> (or ManageMasterUserPassword=true), a small orderable class, a DB subnet group); poll DescribeDBInstances until DBInstanceStatus='available'.
2. Read DBInstance.Endpoint.Address/.Port and attempt a TDS login with pymssql (database='master', encryption='require', login_timeout=30).
3. Observe that no login ever completes and that no server error 18456 is returned either — the client only times out.
4. Replay rds.sqlserver-express-admin-login-identity-and-privilege-boundary, rds.sqlserver-express-database-table-round-trip-visible-to-second-session, rds.sqlserver-express-managed-secret-login-and-dynamic-parameter-applies and rds.sqlserver-express-transaction-rollback-and-unique-constraint-violation.
