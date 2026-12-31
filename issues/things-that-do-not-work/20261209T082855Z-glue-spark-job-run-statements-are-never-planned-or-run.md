Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.materialized-view-full-refresh-task-run-succeeds glue.materialized-view-refresh-run-is-listed-for-its-view glue.materialized-view-refresh-run-stopped-on-request
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.materialized-view-full-refresh-task-run-succeeds|run#17|AssertionError|assert built["JobRunState"] == "SUCCEEDED", (
Issue-Key: glue.materialized-view-refresh-run-is-listed-for-its-view|run#19|AssertionError|assert defined["JobRunState"] == "SUCCEEDED", (
Issue-Key: glue.materialized-view-refresh-run-stopped-on-request|run#27|AssertionError|assert build["JobRunState"] == "SUCCEEDED", (
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# glue: a Spark job run's `spark.sql` statements are never planned or run, so a script that builds an Iceberg table and a materialized view fails

> _Filed as the still-open cause of `20261209T082855Z-glue-4-net-new-causes-spark-job-runs.md`, whose other three causes are closed. It carries that bundle's three materialized-view check ids and nothing else; nothing of it has been fixed._

## Operation
StartJobRun

## Description
A Glue Spark job run's script submits its statements through `spark.sql`, and no engine plans or runs them.

AWS: `StartJobRun` on a `glueetl` job whose `Command.ScriptLocation` points at a readable script runs that script on a Glue Spark runtime, where the session's catalog IS the AWS Glue Data Catalog: a statement resolves its relations there, reads the data they point at, and applies its effect. `GetJobRun` then reports `JobRunState` SUCCEEDED and carries no `ErrorMessage`, and the script's catalog and Amazon S3 side effects — here an Iceberg base table and an aggregate materialized view over it — are visible afterwards. Smithy: `GetJobRun` output `JobRun.JobRunState` (enum `JobRunState` includes SUCCEEDED/FAILED) and `JobRun.ErrorMessage`; recorded behavior pins SUCCEEDED for a valid script.

Emulator: every statement is answered by the seam's own "no engine" refusal, so the run settles `FAILED` carrying the emulator-authored `ErrorMessage` 'SparkException: this program was given no engine to plan and run a statement on, so none was run' — a message AWS never emits — and no base table, no view and no refresh work ever exists.

Why: a client that builds catalog state with a Glue job sees a failed run for a script AWS runs successfully, and every downstream read sees nothing.

Where it is: the Spark runtime this workspace supplies a program leaves the planning of a statement to the service that submitted it, through the seam the interpreter registers (`services/common/src/spark_runtime.rs`, `SessionSql`, reached as `_spark_host.query`); EMR supplies `state::spark_session_sql`, Athena and Clean Rooms their own. The Glue crate supplies NONE, and `services/service-com-amazonaws-glue-awsglue/src/state/job_script.rs` builds the run's `AwsAccess` without `running_statements_on`, so the run is given no engine at all. The same gap is what `20261220T120759Z-emr-serverless-glue-2-causes-spark-sql-statements.md` reports for an EMR Serverless driver and what `20261025T000830Z-glue-job-runs-are-recorded-but-never-executed.md` and `20261029T185330Z-glue-job-runs-are-recorded-but-never-executed-e42472.md` report for other scripts; none of them carries the three materialized-view check ids above.

Fix: an engine of the Glue crate's own behind that seam — the statements a program submits, planned and run against this service's own Data Catalog and the data behind it — plus the Iceberg DATA path the recorded script needs: the crate mints an Iceberg table's metadata document (`state/iceberg_metadata.rs`) and the workspace writes the two Avro containers of a snapshot (`services/common/src/iceberg_manifest.rs`), but nothing in the crate COMMITS a snapshot with data files, which is what `CREATE TABLE ... USING iceberg` followed by an `INSERT` has to leave behind.

## Evidence
AssertionError: "the job building the view ended 'FAILED': 'SparkException: this program was given no engine to plan and run a statement on, so none was run'" (also "job defining the view ended 'FAILED': ..." and "the build job ended 'FAILED': ..."); expected `JobRunState` 'SUCCEEDED' with no `ErrorMessage`.

The first statement each of these scripts submits is a create of its base table, e.g. `CREATE TABLE glue_catalog.<database>.orders (id INT, customer STRING, amount BIGINT) USING iceberg`.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite).
2. `CreateDatabase`, then `CreateJob` a `glueetl` job whose script is in Amazon S3 and whose body submits `spark.sql("CREATE TABLE glue_catalog.<database>.orders (id INT, customer STRING, amount BIGINT) USING iceberg")`.
3. `StartJobRun`, then poll `GetJobRun` for a terminal `JobRunState` and read `ErrorMessage`.
4. Expected: SUCCEEDED with no `ErrorMessage`, and `GetTable` of the created table answering an Iceberg table whose `metadata_location` names an object the object store holds. Observed: FAILED with the "no engine" SparkException.

## Note on the checks
Each of the three checks goes on, after the build job, to a materialized view refresh task run: `StartMaterializedViewRefreshTaskRun`, `ListMaterializedViewRefreshTaskRuns` and `StopMaterializedViewRefreshTaskRun` are all still 501 scaffolds (they carry the `SCAFFOLDED, NOT IMPLEMENTED` header), each owned by its own stub issue, so these checks reach a verdict only once those are implemented as well.
