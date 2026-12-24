Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__firehose__glue__s3.injected-projection-like-filter-rejected-while-a-constant-expression-reads-the-partition athena__firehose__glue__s3.injected-projection-query-without-its-key-rejected-over-firehose-partitions athena__firehose__glue__s3.firehose-rows-in-a-day-partitioned-iceberg-table-land-in-date-typed-partitions
Issue-Key: athena__firehose__glue__s3.injected-projection-like-filter-rejected-while-a-constant-expression-reads-the-partition|run#24|AssertionError|assert exact == _ROWS["tenant-north"], f"tenant-north rows were {exact!r}"
Issue-Key: athena__firehose__glue__s3.injected-projection-query-without-its-key-rejected-over-firehose-partitions|run#24|AssertionError|assert north == _ROWS["tenant-north"], f"tenant-north rows were {north!r}"
Issue-Key: athena|StartQueryExecution|InvalidRequestException
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.firehose#Firehose_20150804 com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: e9e52107eccfcd3e9cad1eb80894920a59ef33fb

# athena__firehose__glue__s3: an injected-projection partition is never read (static-equality query returns no rows) and Iceberg PARTITIONED BY transforms are a syntax error (2 causes)

> _Note: this issue was identified against the code base at commit `e9e52107eccfcd3e9cad1eb80894920a59ef33fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Two net-new root causes on the Firehose -> S3/Glue -> Athena path. Both are reported fresh because the suite no longer marks these checks as owned: the open issue 20261216T203440Z-athena-firehose-glue-s3-conversion-buffering-hint-floor.md describes the same two areas (its Cause 2 and Cause 3) but its replay keys bind the later refusal assertions (run#27 / run#29), and the checks now fail EARLIER, on the positive read, so that issue's keys no longer cover what is failing. The other failures the suite lists for this service are owned by that issue and are not restated here.

Cause 1 of 2: a static-equality query on an INJECTED projected partition column returns zero rows.
AWS: for a Glue table carrying projection.enabled=true, projection.<col>.type=injected and storage.location.template='s3://<bucket>/<prefix>/<col>=${<col>}/', Athena resolves the predicate value into the template and scans exactly the object(s) under that one partition prefix, so 'SELECT id FROM events WHERE tenant = ''tenant-north''' returns the rows delivered under events/tenant=tenant-north/, and 'WHERE tenant IN (...)' or an expression over literals only (lower('TENANT-SOUTH')) resolves the same way. Reference: https://docs.aws.amazon.com/athena/latest/ug/partition-projection-dynamic-id-partitioning.html. Smithy: StartQueryExecution accepts the statement (HTTP 200, QueryExecutionId) and the outcome is read from GetQueryExecution; the model states nothing about projection, so the partition-resolution rule is recorded/documented behavior.
Emulator: the query ends SUCCEEDED but its result set holds only the header row — the check reads [] where the two delivered ids are expected ('tenant-north rows were []'). The Firehose delivery is confirmed first (objects exist under events/tenant=tenant-north/ and events/tenant=tenant-south/), so the rows are on S3 and it is the read that resolves nothing: the storage.location.template is not expanded, so no prefix is scanned. The companion refusal behaviour is still wrong too — a query with NO static equality, or one using LIKE, must end FAILED with AthenaError ErrorCategory 2, ErrorType 1100 and ErrorMessage 'CONSTRAINT_VIOLATION: For the injected projected partition column <col>, the WHERE clause must contain only static equality conditions, and at least one such condition must be present.' (fixed text; <col> is the partition column name from the table, and the LIKE case appends ' Predicates provided cannot be converted to a valid partition.') with Statistics.DataScannedInBytes 0 — but it is unreachable while the positive read returns nothing.
Why: a client that models tenant-style partitions with injected projection (the documented way to avoid registering millions of partitions) reads an empty table for every value, and gets no error telling it why — queries silently lose data instead of failing.
Fix: the partition-projection resolution in the query planner behind StartQueryExecution (expand storage.location.template for injected columns from the static equality predicate, then scan that prefix), plus the injected-type predicate check that produces the CONSTRAINT_VIOLATION refusal.
Traces: athena__firehose__glue__s3.injected-projection-like-filter-rejected-while-a-constant-expression-reads-the-partition, athena__firehose__glue__s3.injected-projection-query-without-its-key-rejected-over-firehose-partitions

Cause 2 of 2: an Iceberg partition transform inside PARTITIONED BY is rejected at submission.
AWS: StartQueryExecution accepts 'CREATE TABLE <t> (id string, ts timestamp) PARTITIONED BY (day(ts)) LOCATION ''s3://<bucket>/<prefix>/'' TBLPROPERTIES (''table_type''=''ICEBERG'')' — HTTP 200 with a QueryExecutionId — and the table partitions by UTC day, each partition value typed date (readable as partition.ts_day through <table>$partitions). Reference: https://docs.aws.amazon.com/athena/latest/ug/querying-iceberg-creating-tables.html. Smithy: StartQueryExecution models InvalidRequestException (HTTP 400) only for a request it cannot accept; a statement it accepts reports failures through GetQueryExecution's Status.
Emulator: StartQueryExecution answers HTTP 400 InvalidRequestException with message 'line 1:68: mismatched input ''(''' — fixed text 'line <line>:<col>: mismatched input ' followed by the offending token, with line/column and token taken from the submitted statement. The statement never runs, so no Iceberg table exists and the Firehose Iceberg destination has nothing to write to.
Why: every Iceberg hidden-partitioning DDL (day/hour/month/year/bucket/truncate transforms) fails at the API, so Iceberg tables cannot be created at all through Athena and the whole Firehose-to-Iceberg path is unreachable.
Fix: the SQL grammar used by the StartQueryExecution pre-parse (accept transform calls in PARTITIONED BY) and the Iceberg DDL path that registers the partition spec.
Traces: athena__firehose__glue__s3.firehose-rows-in-a-day-partitioned-iceberg-table-land-in-date-typed-partitions

## Evidence
Cause 1: expected 'SELECT id FROM events WHERE tenant = ''tenant-north''' to return the ids delivered under events/tenant=tenant-north/ | got an empty result set (AssertionError: tenant-north rows were []) in both checks, after the harness confirmed objects exist under events/tenant=tenant-north/ and events/tenant=tenant-south/ and nothing under the error prefix. The subsequent refusals the checks assert (State FAILED, AthenaError {'ErrorCategory': 2, 'ErrorType': 1100, 'ErrorMessage': 'CONSTRAINT_VIOLATION: For the injected projected partition column tenant, the WHERE clause must contain only static equality conditions, and at least one such condition must be present.[ Predicates provided cannot be converted to a valid partition.]'}, DataScannedInBytes 0) are never reached.
Cause 2: expected StartQueryExecution to accept the CREATE TABLE ... PARTITIONED BY (day(ts)) ... TBLPROPERTIES ('table_type'='ICEBERG') statement (HTTP 200 + QueryExecutionId) | got botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the StartQueryExecution operation: line 1:68: mismatched input '('.

## Steps to Reproduce
Cause 1:
1. Create an S3 bucket and a Firehose delivery stream with dynamic partitioning writing to s3://<bucket>/events/tenant=!{partitionKeyFromQuery:tenant}/ ; PutRecordBatch rows for tenant-north (2 rows) and tenant-south (1 row) and wait until objects appear under both prefixes.
2. Glue CreateTable 'events' with PartitionKeys [{tenant,string}] and Parameters {projection.enabled=true, projection.tenant.type=injected, storage.location.template=s3://<bucket>/events/tenant=${tenant}/}.
3. StartQueryExecution("SELECT id FROM events WHERE tenant = 'tenant-north'") in a workgroup with an output location, poll GetQueryExecution to SUCCEEDED and read GetQueryResults: the result set holds no data rows.
4. StartQueryExecution("SELECT id FROM events") and "SELECT id FROM events WHERE tenant LIKE 'tenant-n%'": each ends SUCCEEDED instead of FAILED with the CONSTRAINT_VIOLATION AthenaError.

Cause 2:
1. StartQueryExecution("CREATE TABLE readings (id string, ts timestamp) PARTITIONED BY (day(ts)) LOCATION 's3://<bucket>/warehouse/readings/' TBLPROPERTIES ('table_type'='ICEBERG')") against a Glue database: the call is refused HTTP 400 InvalidRequestException instead of returning a QueryExecutionId.
