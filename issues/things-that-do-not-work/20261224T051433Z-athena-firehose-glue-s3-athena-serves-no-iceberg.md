Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__firehose__glue__s3.firehose-rows-in-a-day-partitioned-iceberg-table-land-in-date-typed-partitions
Issue-Key: athena__firehose__glue__s3.firehose-rows-in-a-day-partitioned-iceberg-table-land-in-date-typed-partitions|_sql#36|AssertionError|assert status["State"] == "SUCCEEDED", f"query {sql!r} ended {status!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.firehose#Firehose_20150804 com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: 1d1556aec050585cce7b25191e4f2a43beb1aa71

# athena__firehose__glue__s3: Athena serves no Iceberg metadata table — a query against "<table>$partitions" fails TABLE_NOT_FOUND

> _Note: this issue was identified against the code base at commit `1d1556aec050585cce7b25191e4f2a43beb1aa71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Cause 1 of 1: the Athena query engine does not resolve the Iceberg metadata tables of a Glue-catalogued Iceberg table, so `SELECT ... FROM "<table>$partitions"` is planned as a missing table.

AWS: for a table registered in the Glue Data Catalog with TBLPROPERTIES ('table_type'='ICEBERG'), Athena exposes the Iceberg metadata tables alongside the data table — `"<table>$partitions"`, `$files`, `$manifests`, `$history`, `$snapshots`. `SELECT CAST(partition.ts_day AS varchar), typeof(partition.ts_day), record_count FROM "readings$partitions"` therefore runs to SUCCEEDED and returns one row per materialised partition; for a table PARTITIONED BY (day(ts)) the partition struct field is named `<column>_day` and is typed `date` (not `timestamp`), and `record_count` is the number of rows in that partition. Reference: https://docs.aws.amazon.com/athena/latest/ug/data-types-timestamps.html and the Athena Iceberg table-metadata documentation. The Smithy model for StartQueryExecution/GetQueryExecution says nothing about the SQL surface, so the metadata-table semantics above are recorded behaviour only; the recorded refusal shape (State, StateChangeReason, AthenaError.ErrorCategory/ErrorType/ErrorMessage) is from the emulator's own answer.

Emulator: everything up to the metadata query now works — the Iceberg CREATE TABLE is accepted, the Firehose Iceberg destination becomes ACTIVE, PutRecordBatch reports FailedPutCount 0 and `SELECT count(*) FROM readings` reaches 3 — and then GetQueryExecution reports State FAILED with StateChangeReason and AthenaError.ErrorMessage "TABLE_NOT_FOUND: line 1:87: Table 'awsdatacatalog.<database>.readings$partitions' does not exist" (ErrorCategory 2, ErrorType 1301, Retryable false). The fixed text is "TABLE_NOT_FOUND: line <line>:<col>: Table '<catalog>.<database>.<name>' does not exist"; the catalog, database, table name and source position are taken from the request. The engine is treating `readings$partitions` as an ordinary catalog name rather than as the `$partitions` metadata view of `readings`.

Why: a client cannot inspect how an Iceberg table is partitioned or how many rows each partition holds. Every Iceberg operational query — checking that a hidden `day()`/`hour()` transform produced the expected UTC-day partitions, confirming the partition value's type, reading per-partition row counts before compaction — depends on the metadata tables, and all of them come back as a user error naming a table the client did not ask for.

Fix: the Athena query engine's catalog resolution in the StartQueryExecution planner — a relation name of the form `<table>$<metadata>` against an Iceberg table must resolve to that table's metadata view and project its columns (`partition` struct with the transform-named fields, `record_count`, `file_count`, ...), instead of being looked up verbatim in the Glue catalog.

Related, not a duplicate: the open issue 20261216T203440Z-athena-firehose-glue-s3-conversion-buffering-hint-floor.md lists this same check under Cause 3 of 5 ("Iceberg partition transforms are a syntax error at submission" — StartQueryExecution answered InvalidRequestException "mismatched input '('" for PARTITIONED BY (day(ts))). That submission-time parse failure no longer occurs: the CREATE TABLE is now accepted and the check runs 160 lines further before dying on the metadata table. This is the next, distinct cause on the same path.

Traces: athena__firehose__glue__s3.firehose-rows-in-a-day-partitioned-iceberg-table-land-in-date-typed-partitions

## Evidence
AssertionError: query 'SELECT CAST(partition.ts_day AS varchar), typeof(partition.ts_day), record_count FROM "readings$partitions"' ended
{'State': 'FAILED',
 'StateChangeReason': "TABLE_NOT_FOUND: line 1:87: Table 'awsdatacatalog.<database>.readings$partitions' does not exist",
 'AthenaError': {'ErrorCategory': 2, 'ErrorType': 1301, 'Retryable': False,
                 'ErrorMessage': "TABLE_NOT_FOUND: line 1:87: Table 'awsdatacatalog.<database>.readings$partitions' does not exist"}}

Expected: State SUCCEEDED with rows
  [("2024-04-18", "date", "2"), ("2024-04-19", "date", "1")]
for three records whose ts values are 2024-04-18T08:15:00Z, 2024-04-18T23:59:30Z and 2024-04-19T00:00:45Z written into a table PARTITIONED BY (day(ts)).

The preceding steps all succeeded in the same run: the Iceberg CREATE TABLE was accepted, the Firehose IcebergDestinationConfiguration stream reached ACTIVE, PutRecordBatch returned FailedPutCount 0, nothing landed under the error prefix, and `SELECT count(*) FROM readings` returned 3 — so the failure is isolated to resolving the `$partitions` metadata table.

## Steps to Reproduce
1. CreateBucket, create an IAM role Firehose can assume, glue.CreateDatabase(<db>), athena.CreateWorkGroup with a ResultConfiguration.OutputLocation in the bucket.
2. athena.StartQueryExecution("CREATE TABLE readings (id string, ts timestamp) PARTITIONED BY (day(ts)) LOCATION 's3://<bucket>/warehouse/readings/' TBLPROPERTIES ('table_type'='ICEBERG')") against <db> — this now succeeds.
3. firehose.CreateDeliveryStream(DeliveryStreamType="DirectPut", IcebergDestinationConfiguration naming the Glue catalog and <db>/readings); wait for ACTIVE.
4. firehose.PutRecordBatch with {"id":"r-1","ts":"2024-04-18T08:15:00Z"}, {"id":"r-2","ts":"2024-04-18T23:59:30Z"}, {"id":"r-3","ts":"2024-04-19T00:00:45Z"}; poll `SELECT count(*) FROM readings` until it reads 3.
5. athena.StartQueryExecution('SELECT CAST(partition.ts_day AS varchar), typeof(partition.ts_day), record_count FROM "readings$partitions"').
   Observed: State FAILED, TABLE_NOT_FOUND naming awsdatacatalog.<db>.readings$partitions.
   Expected: State SUCCEEDED returning one row per UTC day with a date-typed partition value and its record_count.
