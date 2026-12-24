Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.retention-optimizer-run-rate-above-168-hours-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.retention-optimizer-run-rate-above-168-hours-rejected|run#27|AssertionError|assert (code, message) == ("InvalidInputException", expected), (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# CreateTableOptimizer's runRateInHours refusal message is emulator-authored, not AWS's "Run rate for ICEBERG tables must be between 3 and 168 hours"

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTableOptimizer

## Description
Cause 1 of 1: CreateTableOptimizer refuses an out-of-range retentionConfiguration.icebergConfiguration.runRateInHours with the right error code and status but an emulator-authored message, so the refusal's text does not match AWS.

AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) models CreateTableOptimizer.TableOptimizerConfiguration -> RetentionConfiguration.icebergConfiguration -> IcebergRetentionConfiguration.runRateInHours (NullableInteger) and documents the rule in that member: "The interval in hours between retention job runs. ... The value must be between 3 and 168 hours". The model carries no range trait, so the bound is enforced by the operation, and CreateTableOptimizer models InvalidInputException (client, HTTP 400) for it. Recorded behavior: AWS answers HTTP 400 / InvalidInputException whose Message is the single string `Request Validation Failed with error: Run rate for ICEBERG tables must be between 3 and 168 hours (Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: <request id>; Proxy: null)`. Everything in that string is FIXED text except `<request id>`, which is the request id of that very response (the client reads it from ResponseMetadata.RequestId); the status (400), the service token (glue) and the error code (InvalidInputException) are fixed for this refusal class. Note the two distinct fixed fragments AWS uses: the preamble is `Request Validation Failed with error:` (not `Request Validation Failed:`) and the rule is phrased as `Run rate for ICEBERG tables must be between 3 and 168 hours` — it names the table format, not the request member.

Emulator: the create of a retention optimizer with runRateInHours = 169 IS refused, with the correct code InvalidInputException and HTTP 400, but the message reads `Request Validation Failed: runRateInHours must be between 3 and 168 hours (Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: 6b59d9de-2dd0-48c6-aae3-096113f981c5; Proxy: null)` — the preamble drops `with error:` and the rule clause names the request member `runRateInHours` instead of AWS's `Run rate for ICEBERG tables`. (The request id shown is a per-run value and is not itself the divergence.) The surrounding behavior is correct: 168 is accepted and reads back, the delete clears it, and the refused create leaves no optimizer on the table — only the message text diverges.

Why: a client that classifies or surfaces Glue table-optimizer refusals by message text — retry/branch logic keyed on the `Request Validation Failed with error:` preamble, log-scraping, or a test asserting the documented rule sentence — sees a message AWS never emits, so it takes the wrong branch or reports an unrecognised failure for a request AWS rejects in a well-known way. It also hides from the operator which optimizer family (ICEBERG) the bound belongs to.

Fix: the message construction in the CreateTableOptimizer handler's validation of the retention configuration (the runRateInHours bound check), in the glue crate's create_table_optimizer op / its table-optimizer validation helper. The fixed preamble must be `Request Validation Failed with error:` and the rule clause `Run rate for ICEBERG tables must be between 3 and 168 hours`, with only the request id substituted from the response being served; the trailing `(Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: <id>; Proxy: null)` envelope is already correct. Note this is NOT the already-open 20261220T070011Z-glue-lakeformation-createtableoptimizer-accepts-an-optimizer-from-a-caller-holding.md (missing Lake Formation grant enforcement) nor 20261221T213845Z-glue-per-entry-batch-failure-messages-are-emulator.md (per-entry batch messages); this is the CreateTableOptimizer range-refusal message itself.

Traces: glue.retention-optimizer-run-rate-above-168-hours-rejected.

## Evidence
Check glue.retention-optimizer-run-rate-above-168-hours-rejected (mismatch).

Request: CreateTableOptimizer{CatalogId=<account>, DatabaseName=<db>, TableName=orders, Type="retention", TableOptimizerConfiguration={roleArn=<role>, enabled=false, retentionConfiguration={icebergConfiguration={runRateInHours=169}}}} on an Iceberg table, after the identical create at runRateInHours=168 succeeded and was deleted (so the role is proven usable and the refusal cannot be propagation).

Expected (AWS): HTTP 400, Error.Code = "InvalidInputException", Error.Message =
  Request Validation Failed with error: Run rate for ICEBERG tables must be between 3 and 168 hours (Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: <this response's request id>; Proxy: null)

Actual (emulator): HTTP 400, Error.Code = "InvalidInputException" (correct), Error.Message =
  Request Validation Failed: runRateInHours must be between 3 and 168 hours (Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: 6b59d9de-2dd0-48c6-aae3-096113f981c5; Proxy: null)

Assertion raised: `assert (code, message) == ("InvalidInputException", expected)` ->
AssertionError: runRateInHours 169 was refused with 'InvalidInputException': 'Request Validation Failed: runRateInHours must be between 3 and 168 hours (...)'

Diff is text only, in two fixed fragments: `Request Validation Failed:` vs `Request Validation Failed with error:`, and `runRateInHours` vs `Run rate for ICEBERG tables`. The effect assertions after the refusal pass (BatchGetTableOptimizer returns [], so no optimizer was left behind).

Model citation: Smithy IcebergRetentionConfiguration.runRateInHours doc — "The value must be between 3 and 168 hours"; CreateTableOptimizer errors include InvalidInputException (client, httpError 400).

## Steps to Reproduce
1. Boot the emulator and point a Glue client at it.
2. Create an S3 bucket and a Glue database; CreateTable a table `orders` with TableType=EXTERNAL_TABLE, a StorageDescriptor whose Location is s3://<bucket>/orders/, and OpenTableFormatInput={IcebergInput:{MetadataOperation:CREATE, Version:"2"}}.
3. Create an IAM role trusted by glue.amazonaws.com with read/write on the bucket and glue:GetTable/glue:UpdateTable on the table.
4. CreateTableOptimizer(CatalogId=<account>, DatabaseName=<db>, TableName=orders, Type="retention", TableOptimizerConfiguration={roleArn:<role>, enabled:false, retentionConfiguration:{icebergConfiguration:{runRateInHours:168}}}) — succeeds; GetTableOptimizer reads 168 back; DeleteTableOptimizer removes it.
5. Repeat the same CreateTableOptimizer with runRateInHours=169.
6. Observe the ClientError: Code is InvalidInputException and the status is 400 (both correct), but Error.Message begins `Request Validation Failed: runRateInHours must be between 3 and 168 hours` instead of AWS's `Request Validation Failed with error: Run rate for ICEBERG tables must be between 3 and 168 hours`, with the rest of the `(Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: <id>; Proxy: null)` envelope unchanged.
