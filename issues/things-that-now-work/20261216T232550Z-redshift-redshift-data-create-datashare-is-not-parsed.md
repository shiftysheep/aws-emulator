Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__redshift-data.authorize-datashare-rejects-consumer-until-sql-grant
Issue-Key: redshift__redshift-data.authorize-datashare-rejects-consumer-until-sql-grant|run#18|AssertionError|assert made["Status"] == "FINISHED", f"CREATE DATASHARE ended {made['Status']!r}: {made.get('Error')!r}"
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# redshift__redshift-data: CREATE DATASHARE is not parsed by the SQL engine, so datashare creation fails with a syntax error and no datashare can ever be authorized

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Cause 1 of 1: the emulator's SQL grammar does not know the DATASHARE DDL.
  AWS: recorded behavior only — Redshift supports the datasharing DDL, so CREATE DATASHARE <name> submitted through the Redshift Data API ExecuteStatement on an available provisioned cluster ends Status=FINISHED; the created share is then visible to the control-plane datashare operations (DescribeDataShares/AuthorizeDataShare) and the consumer is refused until a SQL GRANT is issued. The Smithy model for redshift-data ExecuteStatement models nothing about SQL grammar, so the engine's accepted statement set is recorded behavior only.
  Emulator: the statement ends Status='FAILED' with Error 'ERROR: syntax error at or near "DATASHARE"' — the parser rejects the keyword outright, so no datashare is ever created and the whole authorize/grant sequence the recording exercises cannot begin.
  Why: cross-cluster data sharing is unusable end to end. A client cannot create a share, so it can neither test the AuthorizeDataShare refusal path (AWS: "The data share isn't available because it doesn't exist.") nor the GRANT that lifts it; the failure also surfaces as a generic parse error rather than anything that tells the caller datasharing is unsupported.
  Fix: the SQL engine's DDL grammar — implement CREATE DATASHARE (and the ALTER DATASHARE ... ADD / GRANT USAGE statements the same flow needs) and register the resulting share in the state the Redshift datashare control-plane operations read.
  Traces: redshift__redshift-data.authorize-datashare-rejects-consumer-until-sql-grant

## Evidence
"AssertionError: CREATE DATASHARE ended 'FAILED': 'ERROR: syntax error at or near \"DATASHARE\"'" — check_redshift__redshift_data_authorize_datashare_rejects_consumer_until_sql_grant.py line 227, asserting made["Status"] == "FINISHED". The check then expects AuthorizeDataShare to refuse an unknown share with "The data share isn't available because it doesn't exist." and to succeed after a SQL GRANT; neither is reached.

## Steps to Reproduce
1. CreateCluster a single-node ra3.large provisioned cluster with admin user 'shareowner' and database 'dev'; wait for available.
2. Call redshift-data ExecuteStatement(ClusterIdentifier=<id>, Database='dev', Sql='CREATE DATASHARE consumerforms') and poll DescribeStatement.
3. The statement ends Status='FAILED' with Error 'ERROR: syntax error at or near "DATASHARE"' instead of FINISHED, so no datashare exists for the subsequent AuthorizeDataShare/GRANT steps.
