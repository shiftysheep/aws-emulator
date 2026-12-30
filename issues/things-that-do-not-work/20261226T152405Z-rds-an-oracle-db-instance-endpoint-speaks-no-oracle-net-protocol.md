Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.oracle-admin-user-contract rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1 rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted rds.oracle-rollback-unique-constraint-and-dynamic-parameter-apply
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.oracle-admin-user-contract|run#15|AssertionError|assert (code, message) == (1017, expected), (
Issue-Key: rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1|_connect#22|AssertionError|raise AssertionError(f"no SQL connection to the instance endpoint: {exc}") from exc
Issue-Key: rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted|_connect#22|AssertionError|raise AssertionError(f"no SQL connection to the instance endpoint: {exc}") from exc
Issue-Key: rds.oracle-rollback-unique-constraint-and-dynamic-parameter-apply|_connect_first#18|TimeoutError|raise TimeoutError("first admin login: the run budget ended first; not graded") from exc
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: c10de5e3fecfedd1bf08ad75b036d28d66a20e37

# rds: an Oracle DB instance's endpoint speaks no Oracle Net protocol, so no session is opened and a wrong password is never answered with ORA-01017

> _Provenance: this is cause 1 of 2 of `20261226T152404Z-rds-no-native-engine-session-can-be-opened.md`, re-filed on its own so it is not recorded as working. Cause 2 of that report — the SQL Server (`sqlserver-*`) endpoint, which completed no TDS login — was fixed by serving the Tabular Data Stream protocol on that endpoint (`services/service-com-amazonaws-rds-amazonrdsv19/src/state/data_plane/tds_wire.rs`); this cause was not, for the reason under "Blocked by" below. The note on the original report about the code base having drifted applies here too._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: an Oracle DB instance's endpoint accepts the TCP connection and then closes it during logon, so no Oracle session is ever established and a wrong password is not refused with ORA-01017.

AWS: Smithy (com.amazonaws.rds#AmazonRDSv19) returns DBInstance.Endpoint of shape com.amazonaws.rds#Endpoint, documented as "represents the information you need to connect to an Amazon RDS DB instance", with Address = "Specifies the DNS address of the DB instance" and Port = "Specifies the port that the database engine is listening on". On AWS a client that reads Address:Port reaches a live Oracle TNS listener (1521 by default) and the server itself answers the logon: the correct master credentials open a session, and an incorrect password is refused by the SERVER with ORA-01017, whose fixed message text is "ORA-01017: invalid username/password; logon denied" (error code 1017; a thin client may append its own Help: line after it). Everything after that — ALTER SYSTEM refused ORA-01031 "insufficient privileges", v$version naming the described engine version, a CharacterSetName actually governing stored bytes (JA16EUCTILDE storing U+FF5E as EUC A1C1, EL8MSWIN1253 storing Greek one byte per letter), ORA-00001 on a duplicate primary key — is recorded behavior reachable only through such a session.

Emulator: every oracledb logon against the published Address:Port is terminated mid-handshake. The client reports code 0 with "DPY-6005: cannot connect to database (CONNECTION_ID=<per-run id>). DPY-4011: the database or network closed the connection" — i.e. the connection is accepted and then closed rather than authenticated. This happens for a wrong password (where AWS sends ORA-01017), for the correct password on the default ORCL service (where AWS opens a session; the retry loop exhausts its whole budget), and for instances whose DBName/service name is a non-default value such as KANADB or GREEKDB. The CONNECTION_ID in the message is a per-run client value and no part of any requirement.

Why: a client doing exactly what AWS documents — read Endpoint.Address/Endpoint.Port and connect — can never log in, so no Oracle behavior at all is observable; and because the refusal arrives as a transport close rather than as a server error, a client cannot distinguish bad credentials (ORA-01017, permanent, do not retry) from a listener that is not up yet (retry), which is precisely the branch every Oracle driver and connection pool keys on.

Fix: the Oracle data-plane listener behind the DB-instance endpoint for the oracle-* engines — it must complete the TNS/logon handshake for the master user instead of closing the socket, and must answer a bad password with the server-sent ORA-01017 error rather than a connection reset.

## Blocked by (as of the commit above)
Serving this needs the SERVER half of Oracle Net — the TNS connect/accept exchange and the Two-Task Common layer above it, including the `O5LOGON` key exchange the `python-oracledb` thin driver authenticates with. That wire is proprietary and has no published specification, no maintained crates.io crate implements its server half (the `oracle` crate is a CLIENT bound to Oracle's own native Instant Client libraries, which are not shippable here), and the only faithful Oracle server is Oracle's own database binary, which needs an external process or container the emulator does not provide — so there is also no independent client in-process to verify an implementation against. A hand-written TNS/TTC server would be an endpoint nothing protocol-capable serves, which is worse than the honest absence. Whoever picks this up needs either a maintained Rust implementation of that server half or a runtime that can run a real Oracle engine.

## Related open issues, named rather than assumed to cover this
`20261109T225353Z-rds-an-oracle-db-instance-publishes-endpoint-address.md` and `20261218T201932Z-rds-an-oracle-db-instance-created-with-a.md` describe the endpoint PUBLICATION defect for these engines; this report is about the protocol spoken at that address once it is reached, and carries the four replay keys above.

## Evidence
  Expected (AWS), rds.oracle-admin-user-contract: connecting to the published Endpoint.Address:Port with the master user and a WRONG password raises an Oracle server error with code 1017 and message 'ORA-01017: invalid username/password; logon denied' (plus the driver's Help: line).
  Actual (emulator): AssertionError: a wrong password must be refused as ORA-01017 with its exact message; got (0, 'DPY-6005: cannot connect to database (CONNECTION_ID=<per-run id>).\nDPY-4011: the database or network closed the connection\nHelp: …#dpy-4011') — error code 0 and a transport close, not a server-sent ORA-01017.
  Expected (AWS), rds.oracle-ja16euctilde-… and rds.oracle-unsupported-character-set-…: the correct master credentials open a session on the published endpoint so the database's CharacterSetName can be exercised.
  Actual (emulator): AssertionError: no SQL connection to the instance endpoint: DPY-6005 / DPY-4011 (identically for the EL8MSWIN1253 instance). The CONNECTION_ID values are per-run and not part of the requirement.
  Corroboration, rds.oracle-rollback-unique-constraint-and-dynamic-parameter-apply: the first admin login on the default ORCL service with the CORRECT password never succeeds — the check's _connect_first retry loop (which fails fast only on a server-sent ORA-01017) runs to the end of its budget: TimeoutError: first admin login: the run budget ended first.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. rds.CreateDBInstance(Engine='oracle-se2', LicenseModel='license-included', DBName='ORCL', MasterUsername='sim2real', MasterUserPassword=<password>, an orderable db.t3/db.m5 class, allocated storage, a DB subnet group); poll DescribeDBInstances until DBInstanceStatus='available'.
3. Read DBInstance.Endpoint.Address and .Port and open an oracledb thin connection to them as the master user with the CORRECT password and service_name='ORCL': observe DPY-6005/DPY-4011 — the server closes the connection instead of completing the logon.
4. Repeat with a WRONG password: observe the same transport close (client code 0) instead of the server-sent ORA-01017 'invalid username/password; logon denied'.
5. Repeat step 2 with CharacterSetName='JA16EUCTILDE' (DBName 'KANADB') or 'EL8MSWIN1253' (DBName 'GREEKDB') and observe the same closed connection.
6. Replay rds.oracle-admin-user-contract, rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1, rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted and rds.oracle-rollback-unique-constraint-and-dynamic-parameter-apply.
