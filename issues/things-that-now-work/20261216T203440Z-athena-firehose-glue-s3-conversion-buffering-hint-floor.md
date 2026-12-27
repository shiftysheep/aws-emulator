Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__firehose__glue__s3.conversion-rejects-size-hint-63-while-64-delivers-parquet-to-athena athena__firehose__glue__s3.update-enabling-conversion-rejects-size-hint-5-while-64-delivers-parquet athena__firehose__glue__s3.injected-projection-like-filter-rejected-while-a-constant-expression-reads-the-partition athena__firehose__glue__s3.injected-projection-query-without-its-key-rejected-over-firehose-partitions athena__firehose__glue__s3.firehose-rows-in-a-day-partitioned-iceberg-table-land-in-date-typed-partitions athena__firehose__glue__s3.hive-timestamp-formats-parse-millis-and-a-joda-pattern-into-one-instant athena__firehose__glue__s3.orc-serializer-output-reads-back-typed-through-athena
Issue-Key: athena__firehose__glue__s3.conversion-rejects-size-hint-63-while-64-delivers-parquet-to-athena|_error#17|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: athena__firehose__glue__s3.update-enabling-conversion-rejects-size-hint-5-while-64-delivers-parquet|_error#17|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: athena__firehose__glue__s3.injected-projection-like-filter-rejected-while-a-constant-expression-reads-the-partition|run#27|AssertionError|assert status["State"] == "FAILED", f"a LIKE filter on the injected key ended {status!r}"
Issue-Key: athena__firehose__glue__s3.injected-projection-query-without-its-key-rejected-over-firehose-partitions|run#29|AssertionError|assert status["State"] == "FAILED", f"a query with no tenant value ended {status!r}"
Issue-Key: athena__firehose__glue__s3.hive-timestamp-formats-parse-millis-and-a-joda-pattern-into-one-instant|_query#27|AssertionError|assert status["State"] in ("QUEUED", "RUNNING"), (
Issue-Key: athena__firehose__glue__s3.orc-serializer-output-reads-back-typed-through-athena|_delivered_keys#20|AssertionError|raise AssertionError(
Issue-Related: 20261216T203440Z-athena-the-query-engine-rejects-or-mis-evaluates.md
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.firehose#Firehose_20150804 com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena__firehose__glue__s3: conversion buffering-hint floor unenforced, injected partition projection unenforced, ORC delivery empty, and Iceberg/Hive SQL rejected (5 causes)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Five net-new root causes across the Firehose -> S3/Glue -> Athena path.

Cause 1 of 5: BufferingHints.SizeInMBs below 64 is accepted while data-format conversion is enabled.
AWS: when ExtendedS3DestinationConfiguration.DataFormatConversionConfiguration.Enabled is true, the buffer size hint must be at least 64 MiB; CreateDeliveryStream (and UpdateDestination turning conversion on) with SizeInMBs=63 or 5 is refused InvalidArgumentException 'BufferingHints.SizeInMBs must be at least 64 when data format conversion is enabled.' (entirely fixed text), and the stream is not created / the destination is unchanged.
Emulator: both calls answered HTTP 200 — the 63 MiB create returned a DeliveryStreamARN and the update returned an empty body.
Why: a stream AWS would never create exists, so clients get a delivery configuration that cannot work and no error to correct.
Fix: the CreateDeliveryStream / UpdateDestination validation of BufferingHints against DataFormatConversionConfiguration.
Traces: athena__firehose__glue__s3.conversion-rejects-size-hint-63-while-64-delivers-parquet-to-athena, athena__firehose__glue__s3.update-enabling-conversion-rejects-size-hint-5-while-64-delivers-parquet

Cause 2 of 5: injected partition projection is not enforced by the query planner.
AWS: for a column with projection.<col>.type=injected, the WHERE clause must contain at least one static equality condition on that column and nothing else; a query with no condition, or one using LIKE, fails as a user error with AthenaError ErrorCategory 2, ErrorType 1100 and ErrorMessage 'CONSTRAINT_VIOLATION: For the injected projected partition column <col>, the WHERE clause must contain only static equality conditions, and at least one such condition must be present.' (the LIKE case appends ' Predicates provided cannot be converted to a valid partition.'), scanning 0 bytes. Only static equality (including an expression over literals such as lower('TENANT-SOUTH')) reads the partition.
Emulator: both queries ended SUCCEEDED.
Why: a client gets rows where AWS refuses the query, and a full-table scan of an injected-projection table (which AWS forbids precisely because it cannot be enumerated) appears to work.
Fix: the partition-projection planner's injected-type predicate check.
Traces: athena__firehose__glue__s3.injected-projection-like-filter-rejected-while-a-constant-expression-reads-the-partition, athena__firehose__glue__s3.injected-projection-query-without-its-key-rejected-over-firehose-partitions

Cause 3 of 5: Iceberg partition transforms are a syntax error at submission.
AWS: StartQueryExecution accepts CREATE TABLE readings (id string, ts timestamp) PARTITIONED BY (day(ts)) LOCATION '...' TBLPROPERTIES ('table_type'='ICEBERG') and the table partitions by UTC day with a date-typed partition value.
Emulator: HTTP 400 InvalidRequestException "line 1:68: mismatched input '('" — the parser does not accept a transform call inside PARTITIONED BY. Fixed text 'line <line>:<col>: mismatched input ' with the position and token from the request.
Fix: the SQL grammar used by StartQueryExecution (Iceberg DDL).
Traces: athena__firehose__glue__s3.firehose-rows-in-a-day-partitioned-iceberg-table-land-in-date-typed-partitions

Cause 4 of 5: format_datetime is not implemented.
AWS: format_datetime(<timestamp>, 'yyyy-MM-dd HH:mm:ss.SSS') renders a timestamp, so Hive timestamp columns written in millis and in a Joda pattern both read back as one instant.
Emulator: FAILED with "no such function: format_datetime in SELECT id, format_datetime(seen, 'yyyy-MM-dd HH:mm:ss.SSS') FROM \"<db>.sightings\" ORDER BY id at offset 11".
Fix: the SQL function registry.
Traces: athena__firehose__glue__s3.hive-timestamp-formats-parse-millis-and-a-joda-pattern-into-one-instant

Cause 5 of 5: an ORC-serializer destination delivers nothing.
AWS: with DataFormatConversionConfiguration using the ORC serializer, buffered records are written as ORC objects under the destination prefix (and conversion failures, if any, land under the error-output prefix).
Emulator: nothing was delivered under 'data/' and 0 objects exist under failed/ — the records are neither converted nor failed, they vanish.
Why: data loss with no error surface anywhere, and the table then reads empty through Athena.
Fix: the Firehose delivery/conversion pipeline's ORC serializer path.
Traces: athena__firehose__glue__s3.orc-serializer-output-reads-back-typed-through-athena

## Evidence
1. expected ('InvalidArgumentException', 'BufferingHints.SizeInMBs must be at least 64 when data format conversion is enabled.') | got HTTP 200 {'DeliveryStreamARN': 'arn:aws:firehose:...:deliverystream/<name>'} for SizeInMBs=63, and HTTP 200 (empty body) for the UpdateDestination with SizeInMBs=5.
2. expected State FAILED, AthenaError {'ErrorCategory': 2, 'ErrorType': 1100, 'ErrorMessage': 'CONSTRAINT_VIOLATION: For the injected projected partition column tenant, the WHERE clause must contain only static equality conditions, and at least one such condition must be present. Predicates provided cannot be converted to a valid partition.'} and DataScannedInBytes 0 | got {'State': 'SUCCEEDED'} for both "SELECT id FROM events WHERE tenant LIKE 'tenant-n%'" and "SELECT id FROM events".
3. expected the CREATE TABLE to run | got InvalidRequestException "line 1:68: mismatched input '('".
4. expected the formatted timestamps | got FAILED 'no such function: format_datetime ...'.
5. expected at least one ORC object under data/ | got "nothing delivered under 'data/'; 0 object(s) under failed/: []".

## Steps to Reproduce
1. CreateDeliveryStream with ExtendedS3DestinationConfiguration where DataFormatConversionConfiguration.Enabled=true and BufferingHints.SizeInMBs=63; and UpdateDestination enabling conversion with SizeInMBs=5.
2. Register a Glue table with projection.enabled=true and projection.tenant.type=injected, deliver rows under the tenant prefixes, then run "SELECT id FROM events" and "SELECT id FROM events WHERE tenant LIKE 'tenant-n%'".
3. StartQueryExecution("CREATE TABLE readings (id string, ts timestamp) PARTITIONED BY (day(ts)) LOCATION 's3://<bucket>/warehouse/readings/' TBLPROPERTIES ('table_type'='ICEBERG')").
4. StartQueryExecution("SELECT id, format_datetime(seen, 'yyyy-MM-dd HH:mm:ss.SSS') FROM \"<db>.sightings\" ORDER BY id").
5. Create a stream whose DataFormatConversionConfiguration uses OrcSerDe, PutRecordBatch a few records, wait out the buffer interval and list the destination and error prefixes.
