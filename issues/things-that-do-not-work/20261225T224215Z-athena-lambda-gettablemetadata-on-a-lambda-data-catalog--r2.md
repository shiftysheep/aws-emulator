Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__lambda.lambda-catalog-table-the-connector-does-not-describe-is-rejected
Issue-Key: athena__lambda.lambda-catalog-table-the-connector-does-not-describe-is-rejected|run#20|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f758111bfb83c70845fab9a93f537c64bcee5c35

# athena__lambda: GetTableMetadata on a LAMBDA data catalog reports a connector error with an emulator-authored GENERIC_USER_ERROR sentence instead of the LambdaFunctionException wording

> _Note: this issue was identified against the code base at commit `f758111bfb83c70845fab9a93f537c64bcee5c35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTableMetadata

## Description
One cause.

Cause 1 of 1: the MetadataException message Athena raises when a federated (LAMBDA-type) data catalog's connector function fails to describe the requested table is emulator-authored.

AWS: Smithy: GetTableMetadata (GET /data-catalogs/{CatalogName}/databases/{DatabaseName}/tables/{TableName}) models MetadataException as a client error with httpError 400, and that is the error class Athena raises when the catalog's Lambda connector answers a GetTableRequest with an exception. Recorded behavior for the message: the fixed text is "Failed to invoke lambda function due to com.amazonaws.services.lambda.invoke.LambdaFunctionException: " and the variable part that follows it is the connector function's own exception message, taken verbatim from the function's failure (in the recording, "no table <database>.<table>" for the database and table named in the request). The error code (MetadataException) and the 400 status are what the model states; the sentence is recorded behavior only.

Emulator: the code and status are right — the call is refused MetadataException — but the Message is a different sentence of the emulator's own composition: "GENERIC_USER_ERROR: Encountered an exception[<python exception class of the connector>] from your LambdaFunction[<function ARN>] executed in context[retrieving meta-data] with message[<connector message>]". None of "GENERIC_USER_ERROR", the "Encountered an exception[...] from your LambdaFunction[...] executed in context[...] with message[...]" frame, the exception class name or the function ARN belongs in AWS's sentence for this error class; AWS states only the LambdaFunctionException frame plus the connector's message.

Why: a client or operator that keys off the refusal sentence of a federated-catalog metadata failure — the common way to tell "the connector raised" apart from "Athena could not reach the connector" — reads a sentence AWS never emits, and cannot recover the connector's message from the documented position. The ARN and the Python exception class also leak emulator-internal detail into a customer-visible message.

Fix: the Athena GetTableMetadata handler's federated-catalog path — the place that maps a LAMBDA connector's failed GetTableRequest onto MetadataException and formats its Message. The Message must be built as the fixed LambdaFunctionException prefix followed by the connector's own message; nothing about the invoked function should appear in it.

Traces: athena__lambda.lambda-catalog-table-the-connector-does-not-describe-is-rejected. The same check's positive legs (the served table reads back with its columns, and the table reads back once the function serves it) are what the refusal leg sits between, so the refusal is the only divergence.

## Evidence
Check athena__lambda.lambda-catalog-table-the-connector-does-not-describe-is-rejected, at:

    got = _refusal(ask)   # ask() = athena.get_table_metadata(CatalogName=catalog, DatabaseName='warehouse', TableName='bins')
    assert got == ("MetadataException",
                   "Failed to invoke lambda function due to com.amazonaws.services.lambda.invoke.LambdaFunctionException: no table warehouse.bins")

Expected (code, message):
  ("MetadataException", "Failed to invoke lambda function due to com.amazonaws.services.lambda.invoke.LambdaFunctionException: no table warehouse.bins")

Actual, as the replay reports it:
  AssertionError: GetTableMetadata for an undescribed table answered ('MetadataException', 'GENERIC_USER_ERROR: Encountered an exception[LookupError] from your LambdaFunction[arn:aws:lambda:us-west-2:000000000000:function:sim2real-xsvc-fedneg-fn-5f7fd73b67f5] executed in context[retrieving meta-data] with message[no table warehouse.bins]')

Fixed text vs. values: in AWS's message the fixed text is "Failed to invoke lambda function due to com.amazonaws.services.lambda.invoke.LambdaFunctionException: "; the only variable part is the connector's own message, here "no table warehouse.bins" (database and table from the request). The emulator's region, account, function name and the "LookupError" class in the quoted actual are per-run values of that recording, not part of any template.

## Steps to Reproduce
1. Clone the repo and replay athena__lambda.lambda-catalog-table-the-connector-does-not-describe-is-rejected.
2. Minimal repro: CreateFunction of a Python connector that answers PingRequest/ListTablesRequest/GetTableRequest and raises for any table name it is not configured to serve; CreateDataCatalog(Type='LAMBDA', Parameters={'function': <function ARN>}).
3. GetTableMetadata(CatalogName=<catalog>, DatabaseName='warehouse', TableName='shelves') — the served table — succeeds.
4. GetTableMetadata(CatalogName=<catalog>, DatabaseName='warehouse', TableName='bins') — a table the connector raises for. Read Error.Code and Error.Message: the code is MetadataException (correct) and the message is the GENERIC_USER_ERROR sentence instead of "Failed to invoke lambda function due to com.amazonaws.services.lambda.invoke.LambdaFunctionException: no table warehouse.bins".
