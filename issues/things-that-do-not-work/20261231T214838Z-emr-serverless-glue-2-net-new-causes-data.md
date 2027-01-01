Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected emr-serverless__glue.unprotected-multi-dialect-view-rejected
Issue-Key: emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected|run#36|AssertionError|assert (refused["error_type"], refused["error"]) == (
Issue-Key: emr-serverless__glue.unprotected-multi-dialect-view-rejected|run#33|AssertionError|assert (refused["error_type"], refused["error"]) == ("ParseException", expected), (
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService com.amazonaws.glue#AWSGlue
Issue-Commit: cf5ad4a112259b61adb55c1d6025dd2a6b607e89

# emr-serverless__glue: 2 net-new causes — Data Catalog view DDL refusals carry the wrong exception class and emulator wording (Lake Formation column refusal, and a non-PROTECTED MULTI DIALECT VIEW refused semantically instead of at the parser)

> _Note: this issue was identified against the code base at commit `cf5ad4a112259b61adb55c1d6025dd2a6b607e89`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
A Spark job run on an EMR Serverless application (emr-7.9.0) that submits Data Catalog view DDL against the Glue catalog is refused by the emulator in both negative cases, but with the wrong exception class and the wrong message text in each. The refusals are the subject of these checks: the driver captures `java_exception.getClass().getName()` and `getMessage()` for every probe, so the class name and the message ARE the observable contract, not incidental wording. Both causes live in the same component (the Spark-SQL statement path that the emulator's job runner uses to resolve statements against the metastore it holds), but they are two distinct refusal rules and must both be closed.

This is not covered by any open issue. 20261209T082855Z-glue-spark-job-run-statements-are-never-planned-or-run.md is about statements never being planned at all; here the statements ARE evaluated and refused, only the classification and the wording diverge. 20261229T085708Z-glue-lakeformation-lake-formation-glue-crawl-surface-a-crawl-registers.md covers crawl-surface refusal wording, not view DDL.

Cause 1 of 2: a PROTECTED MULTI DIALECT VIEW over a base table the definer may only DESCRIBE is refused with the wrong exception class and message.
Failing check: emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected
AWS: recorded behavior only — the Smithy model for emr-serverless/glue models no Spark engine error, so the contract comes from the recording. On AWS the statement `CREATE PROTECTED MULTI DIALECT VIEW <db>.<view> SECURITY DEFINER AS SELECT ... FROM <db>.<table>`, where the definer role holds only DESCRIBE (no SELECT) on `<table>`, fails inside the driver with java class `org.apache.spark.fgac.error.SparkFgacLakeFormationException` and message, after the engine's `; error identifier = <id>` suffix is stripped, exactly `Insufficient LakeFormation permissions to view any column in the table.` — that message is ALL fixed text: it names no database, table or column, and has no variable part. The view is never written to the catalog (a subsequent GetTable answers EntityNotFoundException / "Entity Not Found").
Emulator: the statement is refused, but with class `AnalysisException` and message `Insufficient Lake Formation permission(s): Required Select on <db>.<table>` — fixed text `Insufficient Lake Formation permission(s): Required Select on ` followed by the qualified base-table name taken from the submitted statement. Both the class and the text diverge.
Why: a job or client that catches the FGAC exception by class to tell a Lake Formation authorization refusal apart from an ordinary analysis error sees only a generic AnalysisException, so it cannot classify the failure; and a client matching the documented FGAC message text never matches, because the emulator substitutes its own wording and leaks the base-table identity AWS deliberately withholds.
Fix: the Lake Formation permission gate in the Spark-SQL statement path of the EMR Serverless job runner — it must raise the FGAC exception class with AWS's fixed message, not a generic analysis error built from the resolved table name.

Cause 2 of 2: `CREATE MULTI DIALECT VIEW` without PROTECTED is refused semantically instead of by the parser.
Failing check: emr-serverless__glue.unprotected-multi-dialect-view-rejected
AWS: recorded behavior only. `MULTI DIALECT VIEW` is grammatical on this engine only after `PROTECTED`, so `CREATE MULTI DIALECT VIEW <db>.<view> SECURITY DEFINER AS SELECT ...` never reaches analysis: the driver sees java class `ParseException` with a message of this exact shape — a leading newline, then `[PARSE_SYNTAX_ERROR] Syntax error at or near 'MULTI'.(line 1, pos <P>)`, then a blank line, then `== SQL ==`, the submitted statement verbatim, and a caret line of `<P>` dashes followed by `^^^`, then a trailing newline. Fixed text: `[PARSE_SYNTAX_ERROR] Syntax error at or near 'MULTI'.`, `== SQL ==` and the caret diagram's structure. Variable parts, taken from the request: `<P>` = the character offset of the token `MULTI` in the submitted statement (which also sets the number of dashes), and the statement text itself. Because the refusal is a parse failure, no catalog lookup happens and no view is created.
Emulator: the statement is parsed and then refused in analysis, with class `AnalysisException` and message `Cannot define the Data Catalog view <db>.<view>: a multi dialect view is defined as a PROTECTED view.` — fixed emulator-authored text around the qualified view name from the request. AWS never emits that sentence.
Why: a client that distinguishes a syntax error from a semantic refusal (retryable vs. not, and the reported position used to point at the offending token in a SQL editor or job log) gets the wrong exception class and no position at all; a client matching the engine's `[PARSE_SYNTAX_ERROR]` class of message never matches.
Fix: the SQL grammar/parse stage of the emulator's Spark-SQL statement path — `MULTI DIALECT VIEW` must only be accepted after `PROTECTED`, and the rejection must come out of the parser as a ParseException carrying the `[PARSE_SYNTAX_ERROR] ... at or near 'MULTI'` message and caret diagram, rather than being accepted by the grammar and refused later with emulator wording.

Traces: both failing checks are listed under the `emr-serverless__glue` heading of the behavioral suite; each asserts the probe's `(error_type, error)` pair captured from the Spark driver's stdout.

## Evidence
Check emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected (assertion at check line 344):
  expected (error_type, error) == ('org.apache.spark.fgac.error.SparkFgacLakeFormationException', 'Insufficient LakeFormation permissions to view any column in the table.')
  got      AssertionError: refusal was ('AnalysisException', 'Insufficient Lake Formation permission(s): Required Select on sim2real_emrsv_e4eab842b63a.described')
  (the database name in the emulator's message is a per-run generated name; the divergence is the class and the message template, not that value.)

Check emr-serverless__glue.unprotected-multi-dialect-view-rejected (assertion at check line 356):
  expected (error_type, error) == ('ParseException', "\n[PARSE_SYNTAX_ERROR] Syntax error at or near 'MULTI'.(line 1, pos <offset of MULTI in the submitted DDL>)\n\n== SQL ==\n<the submitted DDL>\n<'-' * offset>^^^\n")
  got      AssertionError: refusal was ('AnalysisException', 'Cannot define the Data Catalog view sim2real_emrsu_5ebf5031c0eb.open_view: a multi dialect view is defined as a PROTECTED view.')

In both checks the positive control in the same job run passes (the PROTECTED view over a SELECT-granted table is created and queried), so the divergence is confined to the refusal path's exception class and message.

## Steps to Reproduce
1. Create an S3 bucket with a CSV prefix, a Lake Formation service role registered on that prefix, and a job/definer role trusted by emr-serverless, glue and lakeformation that can pass itself.
2. Create a Glue database with CreateTableDefaultPermissions: [] and two CSV tables in it (`readable`, `described` for cause 1; `base` for cause 2). Register the data location with Lake Formation after the tables exist.
3. Grant the definer DESCRIBE+CREATE_TABLE on the database, SELECT+DESCRIBE (grantable SELECT) on `readable`/`base`, and DESCRIBE only on `described`.
4. Create an emr-7.9.0 EMR Serverless application and StartJobRun with a PySpark driver that runs each probe statement inside try/except and prints the java exception class and message.
5. Cause 1 — submit `CREATE PROTECTED MULTI DIALECT VIEW <db>.over_described SECURITY DEFINER AS SELECT id, amount FROM <db>.described`. Expect class org.apache.spark.fgac.error.SparkFgacLakeFormationException and message 'Insufficient LakeFormation permissions to view any column in the table.'; the emulator answers AnalysisException with 'Insufficient Lake Formation permission(s): Required Select on <db>.described'.
6. Cause 2 — submit `CREATE MULTI DIALECT VIEW <db>.open_view SECURITY DEFINER AS SELECT id, amount FROM <db>.base`. Expect class ParseException with the [PARSE_SYNTAX_ERROR] ... at or near 'MULTI' message and caret diagram; the emulator answers AnalysisException with 'Cannot define the Data Catalog view <db>.open_view: a multi dialect view is defined as a PROTECTED view.'
7. In both cases confirm the view is absent from the catalog (GetTable -> EntityNotFoundException / 'Entity Not Found'), which the emulator already does correctly.
