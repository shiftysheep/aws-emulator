Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__lambda.lambda-catalog-table-metadata-columns-carry-name-and-type athena__lambda.lambda-catalog-table-the-connector-does-not-describe-is-rejected
Issue-Key: athena|GetTableMetadata|MetadataException
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.lambda#AWSGirApiService
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena__lambda: GetTableMetadata on a LAMBDA data catalog is refused instead of invoking the registered connector (1 cause)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTableMetadata

## Description
Cause 1 of 1: federated (LAMBDA) data catalogs are not served — their metadata operations are refused with an emulator-authored error.
AWS: for a data catalog registered with Type='LAMBDA' and a metadata-function ARN, Athena serves GetTableMetadata (and ListTableMetadata / GetDatabase) by invoking that Lambda connector: it sends a PingRequest, then a GetTableRequest naming {schemaName, tableName}, and turns the connector's GetTableResponse schema into TableMetadata whose Columns each carry Name and Type. A table the connector does not describe is refused with the connector's own failure, not a blanket refusal of the catalog.
Emulator: every metadata read against a LAMBDA catalog answers HTTP 400 MetadataException 'Catalog <name> is a LAMBDA data catalog, whose metadata is served by a metastore this emulator does not host.' — an emulator-authored sentence that exists in no AWS error, returned for both the positive and the negative case, so the connector is never invoked at all.
Why: the whole federated-query surface is unusable, and the message tells a client the target is an emulator rather than reporting an AWS condition — code that branches on MetadataException text or expects the connector's error cannot work.
Fix: the GetTableMetadata/ListTableMetadata handler for Type='LAMBDA' catalogs (invoke the registered metadata function and map its response), and remove the emulator-authored refusal.
Traces: athena__lambda.lambda-catalog-table-metadata-columns-carry-name-and-type, athena__lambda.lambda-catalog-table-the-connector-does-not-describe-is-rejected

## Evidence
Expected: GetTableMetadata(CatalogName=<lambda catalog>, DatabaseName='inventory', TableName='parts') returns TableMetadata with Columns [{'Name': 'part_id', 'Type': 'bigint'}, {'Name': 'title', 'Type': 'string'}, ...] built from the connector's GetTableResponse; an undescribed table is refused with the connector's failure.
Actual: botocore.errorfactory.MetadataException: 'Catalog sim2real_xsvc_fedcat_aa6c1cda3b9b is a LAMBDA data catalog, whose metadata is served by a metastore this emulator does not host.' (same sentence for the negative check's catalog).

## Steps to Reproduce
1. Create a Lambda function that answers PingRequest / ListTablesRequest / GetTableRequest with an Arrow schema.
2. athena:CreateDataCatalog(Type='LAMBDA', Parameters={'metadata-function': <function ARN>, ...}).
3. athena:GetTableMetadata(CatalogName=<that catalog>, DatabaseName='inventory', TableName='parts') — refused MetadataException instead of invoking the function.
