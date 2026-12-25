Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.typed-nulls-carry-no-varchar-value-and-keep-their-column-types athena.array-agg-distinct-collapses-duplicates-overall-and-per-group athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.typed-nulls-carry-no-varchar-value-and-keep-their-column-types|run#12|AssertionError|assert types == [
Issue-Key: athena.array-agg-distinct-collapses-duplicates-overall-and-per-group|run#14|AssertionError|assert ty == "array(integer)", f"typeof reported {ty!r}"
Issue-Key: athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp|run#19|AssertionError|assert status["State"] == "FAILED", f"a zoned-timestamp view column ended {status['State']!r}"
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 2efd6b77cb31a504d476d4847c3c04cda3a3c636

# athena: result column types collapse boolean/date/decimal/array, typeof() drops array parameterization, and a zoned-timestamp view column is accepted (3 causes)

> _Note: this issue was identified against the code base at commit `2efd6b77cb31a504d476d4847c3c04cda3a3c636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryResults

## Description
Three net-new root causes on the Athena-engine-v3 (Trino) query path. The open issue 20261217T011843Z-athena-read-responses-omit-empty-maps-and-structures.md concerns control-plane read responses and does not cover query-result column metadata; no open issue covers these.

Cause 1 of 3: ResultSetMetadata.ColumnInfo.Type is wrong for boolean, date, decimal and array columns — they are reported as the type of some other column class.
AWS: GetQueryResults reports each column's declared Athena type in ColumnInfo.Type: a boolean column is 'boolean', a date column is 'date', a decimal(4,1) column is 'decimal' with Precision 4 and Scale 1, and an array(integer) column is 'array'. Smithy: ColumnInfo.Type is a required String ("The data type of the column"), with Precision/Scale documented for DECIMAL; the concrete spellings are recorded behavior (reference in the check: https://docs.aws.amazon.com/athena/latest/APIReference/API_GetQueryResults.html).
Emulator: for the nine columns (k integer, i integer, s varchar, b boolean, d date, f double, m decimal(4,1), a array(integer), e varchar) it answers ['integer', 'integer', 'varchar', 'integer', 'varchar', 'double', 'double', 'varchar', 'varchar'] — boolean became 'integer', date became 'varchar', decimal became 'double' (so no meaningful Precision/Scale), and array became 'varchar'.
Why: a client that decodes GetQueryResults by ColumnInfo.Type parses a boolean as a number, a date and an array as plain text, and a decimal as a float — losing exactness and the DECIMAL precision/scale contract that Athena guarantees.
Fix: the ColumnInfo type mapping in the query-results handler/state for the Athena v3 engine (the mapper from the query's expression types to Athena type names, including the Precision/Scale it must set for decimal).
Traces: athena.typed-nulls-carry-no-varchar-value-and-keep-their-column-types.

Cause 2 of 3: typeof() over an array value returns the unparameterized name 'array'.
AWS: typeof(array_agg(DISTINCT x)) over integers returns the parameterized Trino type name 'array(integer)' as the row's VarCharValue; typeof always names the element type of a container.
Emulator: the same column comes back with VarCharValue 'array'.
Why: a client (or a test) that reads typeof() to learn the exact result type cannot distinguish array(integer) from array(varchar) or any other array, and any comparison against the documented Trino type name fails.
Fix: the SQL function implementation of typeof in the query engine (its type-name formatter must render parameterized types), the same formatter Cause 1 should feed.
Traces: athena.array-agg-distinct-collapses-duplicates-overall-and-per-group.

Cause 3 of 3: CREATE VIEW with a 'timestamp(3) with time zone' column succeeds instead of being refused.
AWS: a view column whose type is timestamp with time zone cannot be stored in the Hive catalog, so CREATE VIEW ... AS SELECT uid, date_trunc('day', from_iso8601_timestamp('...')) AS ts FROM flat ends with Status.State FAILED and StateChangeReason "Invalid column type for column ts: Unsupported Hive type: timestamp(3) with time zone". Fixed text: "Invalid column type for column <column>: Unsupported Hive type: <type>"; the variable parts are the view column's name (here ts) and the rejected type as the engine spells it (timestamp(3) with time zone). Smithy says nothing about DDL validation (recorded behavior only). The cast-to-timestamp variant of the same view is accepted.
Emulator: the CREATE VIEW ends SUCCEEDED — the zoned column type is never validated, so the view is registered.
Why: a client gets a view AWS would have refused; it then reads a column whose type the Hive catalog cannot represent, and the error surfaces later (or not at all) instead of at CREATE VIEW, hiding a schema defect the recording shows AWS rejects up front.
Fix: the CREATE VIEW path of the query-execution handler — column-type validation against the Hive-storable types before the view is registered in the catalog.
Traces: athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp.

## Evidence
Cause 1 — athena.typed-nulls-carry-no-varchar-value-and-keep-their-column-types:
  query: SELECT * FROM (VALUES (0, CAST(NULL AS integer), CAST(NULL AS varchar), CAST(NULL AS boolean), CAST(NULL AS date), CAST(NULL AS double), CAST(NULL AS decimal(4,1)), CAST(NULL AS array(integer)), ''), (1, 7, 'seven', true, DATE '2024-02-29', 2.5, DECIMAL '12.5', ARRAY[3, 4], 'x')) AS t(k,i,s,b,d,f,m,a,e) ORDER BY k
  expected ColumnInfo.Type: ['integer','integer','varchar','boolean','date','double','decimal','array','varchar']
  actual:                   ['integer','integer','varchar','integer','varchar','double','double','varchar','varchar']

Cause 2 — athena.array-agg-distinct-collapses-duplicates-overall-and-per-group:
  query: SELECT array_agg(DISTINCT x) AS xs, typeof(array_agg(DISTINCT x)) AS ty, array_sort(array_agg(DISTINCT x)) AS sorted_xs FROM (VALUES 1, 1, 2) AS t(x)
  expected typeof: 'array(integer)'
  actual:          'array'

Cause 3 — athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp:
  statement: CREATE VIEW zoned_view AS SELECT uid, date_trunc('day', from_iso8601_timestamp('2026-12-08T13:45:10Z')) AS ts FROM flat
  expected: Status.State 'FAILED', StateChangeReason "Invalid column type for column ts: Unsupported Hive type: timestamp(3) with time zone"
  actual:   Status.State 'SUCCEEDED'

## Steps to Reproduce
1. CreateWorkGroup with ManagedQueryResultsConfiguration.Enabled=true, EnforceWorkGroupConfiguration=true, EngineVersion.SelectedEngineVersion='Athena engine version 3'.
2. Cause 1: StartQueryExecution with the two-row VALUES query above, poll to SUCCEEDED, then GetQueryResults and inspect ResultSet.ResultSetMetadata.ColumnInfo — the boolean, date, decimal(4,1) and array(integer) columns report integer/varchar/double/varchar.
3. Cause 2: StartQueryExecution with "SELECT array_agg(DISTINCT x) AS xs, typeof(array_agg(DISTINCT x)) AS ty, array_sort(array_agg(DISTINCT x)) AS sorted_xs FROM (VALUES 1, 1, 2) AS t(x)" and read the ty column — 'array' instead of 'array(integer)'.
4. Cause 3: create a database and an external table `flat` (uid string) over a JSON prefix, then StartQueryExecution of "CREATE VIEW zoned_view AS SELECT uid, date_trunc('day', from_iso8601_timestamp('2026-12-08T13:45:10Z')) AS ts FROM flat" in that database and poll GetQueryExecution — it ends SUCCEEDED instead of FAILED with the Unsupported-Hive-type reason.
