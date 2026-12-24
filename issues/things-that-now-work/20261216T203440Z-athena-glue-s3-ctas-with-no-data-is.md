Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__glue__s3.ctas-with-no-data-into-a-non-empty-location-fails-without-a-table athena__glue__s3.ctas-with-no-data-registers-an-empty-hive-table-at-its-location athena__glue__s3.explain-of-a-table-missing-from-the-catalog-is-rejected-and-scans-nothing athena__glue__s3.explain-scans-no-data-while-select-and-explain-analyze-scan-the-table
Issue-Key: athena__glue__s3.explain-of-a-table-missing-from-the-catalog-is-rejected-and-scans-nothing|run#35|AssertionError|assert again["Statistics"]["DataScannedInBytes"] == 0, (
Issue-Key: athena__glue__s3.explain-scans-no-data-while-select-and-explain-analyze-scan-the-table|run#32|AssertionError|assert table in plan, f"the EXPLAIN plan does not name the table {table!r}: {plan[:400]!r}"
Issue-Related: 20261216T203440Z-athena-the-query-engine-rejects-or-mis-evaluates.md
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena__glue__s3: CTAS 'WITH NO DATA' is refused at submission, and EXPLAIN returns an empty plan while scanning the table (3 causes)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Three net-new root causes in statement parsing and EXPLAIN planning. (The other failures the suite lists for this service are already owned by open issues and are not restated here.)

Cause 1 of 3: CREATE TABLE AS SELECT ... WITH NO DATA is rejected as a syntax error.
AWS: StartQueryExecution accepts a CTAS whose SELECT is followed by WITH NO DATA; the statement registers an empty Hive table at its external_location, and the same statement aimed at a non-empty location fails as a query (HIVE_PATH_ALREADY_EXISTS) without creating a table.
Emulator: StartQueryExecution answers HTTP 400 InvalidRequestException "line 1:256: mismatched input 'WITH'" (and 'line 1:255' for the sibling statement) — fixed text 'line <line>:<col>: mismatched input ' with the position and token from the request. The statement never runs, so neither the happy path nor the location refusal is reachable.
Why: a documented CTAS form fails at the API, and schema-only table creation is impossible.
Fix: the SQL grammar used by the StartQueryExecution pre-parse (CTAS WITH NO DATA).
Traces: athena__glue__s3.ctas-with-no-data-registers-an-empty-hive-table-at-its-location, athena__glue__s3.ctas-with-no-data-into-a-non-empty-location-fails-without-a-table

Cause 2 of 3: EXPLAIN reports bytes scanned.
AWS: EXPLAIN only plans, so the QueryExecution's Statistics.DataScannedInBytes is 0 (EXPLAIN ANALYZE, which does execute, is what scans).
Emulator: the succeeding EXPLAIN reported 15 bytes scanned — exactly the size of the one object behind the table, i.e. the statement was executed rather than planned.
Why: cost estimates and the scan-based billing signal are wrong, and a client cannot use EXPLAIN as the free dry run it is.
Fix: the EXPLAIN path in the query-execution handler (plan without reading, and report zero scanned bytes).
Traces: athena__glue__s3.explain-of-a-table-missing-from-the-catalog-is-rejected-and-scans-nothing

Cause 3 of 3: EXPLAIN returns no plan text.
AWS: EXPLAIN SELECT ... FROM <table> SUCCEEDS and its result set holds the distributed plan, whose text names the scanned table (and, for EXPLAIN ANALYZE, the executed plan with row counts).
Emulator: the result set is empty — the assembled plan text was '' and does not name the table 'readings'.
Why: EXPLAIN is unusable for the thing it exists for; tools that parse the plan get nothing.
Fix: the EXPLAIN result-set serializer (plan rendering).
Traces: athena__glue__s3.explain-scans-no-data-while-select-and-explain-analyze-scan-the-table

## Evidence
1. expected the CTAS to run | got botocore.errorfactory.InvalidRequestException: "line 1:256: mismatched input 'WITH'" and "line 1:255: mismatched input 'WITH'" from StartQueryExecution.
2. expected Statistics.DataScannedInBytes == 0 for EXPLAIN | got 15 (the whole backing object).
3. expected the plan text to name the table 'readings' | got '' (no plan rows at all).

## Steps to Reproduce
1. StartQueryExecution("CREATE TABLE <db>.t WITH (format = 'TEXTFILE', external_location = 's3://<bucket>/t/') AS SELECT 1 AS id WITH NO DATA").
2. Register a Glue table over one CSV object and run StartQueryExecution("EXPLAIN SELECT code FROM <db>.<table>"); read QueryExecution.Statistics.DataScannedInBytes.
3. Run the same EXPLAIN and read its GetQueryResults rows.
