Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__rds-data.aurora-mysql-data-api-rejects-a-postgresql-cast-and-runs-mysql-json-and-auto-increment
Issue-Key: rds__rds-data.aurora-mysql-data-api-rejects-a-postgresql-cast-and-runs-mysql-json-and-auto-increment|_refusal#16|AssertionError|raise AssertionError(f"expected the statement to be refused, it returned {result!r}")
Issue-Finder-Service: com.amazonaws.rdsdata#RdsDataService
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.rdsdata#RdsDataService
Issue-Commit: ea7efc3de848d283e53555ebd4fb81602fa0cd11

# rds-data ExecuteStatement parses every statement as PostgreSQL, so an aurora-mysql cluster accepts a PostgreSQL '::' cast instead of refusing it with MySQL syntax error 1064

> _Note: this issue was identified against the code base at commit `ea7efc3de848d283e53555ebd4fb81602fa0cd11`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Cause 1 of 1: the Data API data plane reads caller SQL in ONE dialect (PostgreSQL) whatever engine the addressed DB cluster runs, so PostgreSQL-only grammar is accepted on an Aurora MySQL cluster and the statement commits instead of being refused. Failing check id: rds__rds-data.aurora-mysql-data-api-rejects-a-postgresql-cast-and-runs-mysql-json-and-auto-increment (the suite lists it under the heading `rds__rds-data`; the diverging call is rds-data ExecuteStatement, so the issue is filed against rds-data).

AWS: ExecuteStatement is an HTTP front end over the engine the addressed cluster actually RUNS. On a DB cluster whose Engine is aurora-mysql the statement is parsed by MySQL, which has no '::' cast operator, so `INSERT INTO <table> (v) VALUES ('5'::int)` is a parse error. The Data API surfaces an error the database raised as the modeled DatabaseErrorException — Smithy: ExecuteStatement error DatabaseErrorException, errorKind client, httpError 400, doc "There was an error in processing the SQL statement." — with the engine's own sentence, vendor error code and SQLSTATE in the message. For a MySQL parse error that message is: the fixed opening text `You have an error in your SQL syntax; `, then the server's own prose for the offending fragment (variable: the MySQL/Aurora server version and the SQL text at and after the offending token, taken from the request), then the fixed Data API suffix `; Error code: 1064; SQLState: 42000`. 1064 / 42000 are MySQL's fixed parse-error code and SQLSTATE and are part of the requirement; nothing is written by the refused statement, so a following `SELECT COUNT(*)` reads 0.

Emulator: the same call on an aurora-mysql cluster (created with Engine=aurora-mysql, EnableHttpEndpoint=true, a db.serverless writer available) returns HTTP 200 with `{"numberOfRecordsUpdated": 1, "generatedFields": [{"longValue": 1}]}` — the PostgreSQL cast parses, the row is inserted and the AUTO_INCREMENT id is handed back. No error is raised at all. The state module says so in its own words: "a statement is parsed as PostgreSQL" for every cluster (services/service-com-amazonaws-rdsdata-rdsdataservice/src/state.rs, module docs "The PostgreSQL the API advertises"), and EngineFamily::MySql only switches the WORDING of a diagnostic (mysql::mysql_diagnostic), the built-in function set (EngineFamily::dialect / dialect_builtins) and implicit-DDL-commit behaviour — never the grammar a statement is accepted under.

Why: a client that targets Aurora MySQL through the Data API gets the opposite answer from the emulator and from AWS. Dialect mistakes that AWS rejects at parse time are silently accepted and COMMITTED here, so a test suite that pins "this PostgreSQL-ism must be refused on our MySQL cluster" passes against the emulator and fails against AWS, and migration/portability checks that assert a 400 DatabaseErrorException instead see a 200 with a row written. Clients branching on Error code 1064 / SQLState 42000 never see that branch.

Fix: the statement front end of the rds-data data plane — the dialect selection in crate::state (the `postgres` front end is applied unconditionally; EngineFamily must select the grammar a statement is parsed and rendered under, not only the diagnostic wording), with ExecuteStatement's handler mapping the resulting parse failure to DatabaseErrorException at HTTP 400 carrying MySQL's 1064 / 42000 message, and nothing committed.

Traces: rds__rds-data.aurora-mysql-data-api-rejects-a-postgresql-cast-and-runs-mysql-json-and-auto-increment. Note for the fixer: the earlier assertions of that check (VERSION()/AURORA_VERSION() agreeing with the cluster's EngineVersion, JSON_EXTRACT, and the AUTO_INCREMENT insert reporting generatedFields) already PASS, so the MySQL built-ins are in place — only the grammar gate is missing. Not covered by the open rds-data issues 20261023T045849Z-rds-data-skips-resource-secret-and-transaction-preconditions.md, 20261107T062403Z-rds-data-a-terminated-transaction-is-forgotten-so.md or 20261222T182554Z-rds-data-batchexecutestatement-never-enforces-the-data-api.md, none of which concerns engine dialect.

## Evidence
Expected (AWS, aurora-mysql cluster): ExecuteStatement(sql="INSERT INTO <table> (v) VALUES ('5'::int)") is refused with HTTP 400 and Error.Code "DatabaseErrorException"; Error.Message begins with the fixed text "You have an error in your SQL syntax; " and ends with the fixed text "; Error code: 1064; SQLState: 42000" (the prose between them is the MySQL server's own, naming the server version and the offending SQL fragment from the request). The table is left empty: SELECT COUNT(*) reads [[{"longValue": 0}]].

Actual (emulator): HTTP 200, body {"numberOfRecordsUpdated": 1, "generatedFields": [{"longValue": 1}]}. The check's helper raised: AssertionError: expected the statement to be refused, it returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'numberOfRecordsUpdated': 1, 'generatedFields': [{'longValue': 1}]} (check_rds__rds_data_aurora_mysql_data_api_rejects_a_postgresql_cast_and_runs_mysql_json_and_auto_increment.py line 214 -> _refusal line 175). The row the refused statement should never have written is present.

## Steps to Reproduce
1. rds.CreateDBCluster with Engine=aurora-mysql, DatabaseName=enginecheck, ManageMasterUserPassword=true, EnableHttpEndpoint=true, ServerlessV2ScalingConfiguration {MinCapacity 0.5, MaxCapacity 1.0}, a DB subnet group and a security group; then rds.CreateDBInstance with DBInstanceClass=db.serverless in that cluster and wait for DBInstanceStatus=available and the cluster Status=available with MasterUserSecret.
2. rds-data.ExecuteStatement(resourceArn=<cluster arn>, secretArn=<MasterUserSecret.SecretArn>, database="enginecheck", sql="CREATE TABLE items (id INT AUTO_INCREMENT PRIMARY KEY, v INT NOT NULL)").
3. rds-data.ExecuteStatement(... sql="INSERT INTO items (v) VALUES ('5'::int)").
   Expected: ClientError DatabaseErrorException, HTTP 400, message "You have an error in your SQL syntax; ... ; Error code: 1064; SQLState: 42000".
   Observed: HTTP 200 with numberOfRecordsUpdated 1 and generatedFields [{"longValue": 1}].
4. rds-data.ExecuteStatement(... sql="SELECT COUNT(*) FROM items") — expected [[{"longValue": 0}]], observed a row count of 1.
