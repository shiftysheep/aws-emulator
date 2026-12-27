Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__lakeformation.orphan-file-deletion-optimizer-rejected-without-a-lake-formation-table-grant glue__lakeformation.snapshot-retention-optimizer-rejected-without-a-lake-formation-table-grant
Issue-Key: glue__lakeformation.orphan-file-deletion-optimizer-rejected-without-a-lake-formation-table-grant|_refused#25|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: glue__lakeformation.snapshot-retention-optimizer-rejected-without-a-lake-formation-table-grant|_refused#25|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.lakeformation#AWSLakeFormation
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: ffd8b8e27e13d686376f367170d8846af0fd3d03

# CreateTableOptimizer accepts an optimizer from a caller holding no Lake Formation grant on the table, instead of AccessDeniedException "Insufficient Lake Formation permission(s): Required Describe on <table>"

> _Note: this issue was identified against the code base at commit `ffd8b8e27e13d686376f367170d8846af0fd3d03`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTableOptimizer

## Description
One net-new root cause in the Glue table-optimizer path, not covered by the open issue 20261216T225108Z-glue-lakeformation-lake-formation-grants-are-not-enforced-in-glue.md (that issue's causes are SearchTables filtering, data-cells-filter schema/version validation, CreateCrawler Lake Formation credentials and crawler TablePrefix handling; it does not touch table optimizers) nor by 20261216T225108Z-glue-batchgettableoptimizer-stub.md (an unimplemented BatchGetTableOptimizer stub, a different operation).

Cause 1 of 1: CreateTableOptimizer performs no Lake Formation authorization on the target table.

AWS: on a table Lake Formation governs (a database created with an empty CreateTableDefaultPermissions, so IAM_ALLOWED_PRINCIPALS is not on the table and Lake Formation alone decides), a caller that is not the table's creator and holds no Lake Formation grant on the table is refused CreateTableOptimizer even when its IAM policy allows glue:CreateTableOptimizer, glue:GetTable, glue:UpdateTable, iam:PassRole on the worker role and lakeformation:GetDataAccess. The refusal is AccessDeniedException (Smithy: Glue CreateTableOptimizer errors include AccessDeniedException, client error, HTTP 400) and the message begins with the fixed text "Insufficient Lake Formation permission(s): Required Describe on " followed by the variable part — the unqualified name of the table named in the request's TableName (Glue then appends a wrapper beginning " (Service: " carrying status code and request id, which varies per run and is not a requirement). Nothing is created by the refused call, so a following GetTableOptimizer on the same CatalogId/DatabaseName/TableName/Type is EntityNotFoundException. Once the caller is granted ALTER on the table in Lake Formation, the identical CreateTableOptimizer request is accepted and GetTableOptimizer reads the configuration back (enabled true, the declared roleArn and the per-type configuration). This holds for both optimizer types the checks exercise, Type=orphan_file_deletion and Type=retention. Reference: https://docs.aws.amazon.com/glue/latest/dg/enable-orphan-file-deletion.html

Emulator: the grant-less caller's CreateTableOptimizer answers HTTP 200 with an empty body ({} / content-length 2), i.e. the optimizer is created for a principal Lake Formation holds no grant for. The replay shows the call that must be refused returning {'ResponseMetadata': {'HTTPStatusCode': 200, ...}} with no Error member. No Lake Formation lookup happens at all: the result is the same for the creator and for an unrelated assumed role.

Why: a client gets the inverse of AWS's authorization answer. Code that asserts least-privilege (that an operator role cannot enable or reconfigure compaction/retention/orphan-file-deletion, which runs with a pass-role identity that writes into the table's S3 location and rewrites its Iceberg metadata) passes against the emulator and fails against AWS; conversely, code written to recover from the documented AccessDeniedException never sees it and cannot exercise its grant-then-retry path. Because the refused call is instead persisted, the subsequent EntityNotFoundException probe also diverges and the cleanup/ownership model of the optimizer differs from AWS.

Fix: the Lake Formation authorization precondition in the Glue CreateTableOptimizer handler (services/service-com-amazonaws-glue-awsglue/src/ops/create_table_optimizer.rs) — resolve the caller principal, consult the Lake Formation grant state for the target table, and return AccessDeniedException with the message above when the caller holds neither a table grant (ALTER) nor creator standing, persisting nothing in that case. The same precondition belongs on the sibling Update/Delete table-optimizer handlers.

Traces: glue__lakeformation.orphan-file-deletion-optimizer-rejected-without-a-lake-formation-table-grant, glue__lakeformation.snapshot-retention-optimizer-rejected-without-a-lake-formation-table-grant.

## Evidence
Both checks fail at the same assertion. Expected: ClientError with Error.Code "AccessDeniedException" and Error.Message "Insufficient Lake Formation permission(s): Required Describe on <TableName>" (fixed prefix; <TableName> is the table from the request), HTTP 400, nothing created (a following GetTableOptimizer => EntityNotFoundException).

Actual (glue__lakeformation.orphan-file-deletion-optimizer-rejected-without-a-lake-formation-table-grant, Type=orphan_file_deletion): AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}} — an accepted CreateTableOptimizer with an empty body.

Actual (glue__lakeformation.snapshot-retention-optimizer-rejected-without-a-lake-formation-table-grant, Type=retention): AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}}.

(The request ids and timestamps in the recorded responses are per-run values and are not part of the requirement.)

## Steps to Reproduce
Replay the two checks in trace_ids. Minimal repro:
1. Create an S3 bucket and a Glue database with DatabaseInput={'Name': db, 'CreateTableDefaultPermissions': []} so Lake Formation alone governs the table.
2. Create an Iceberg table in it (CreateTable with OpenTableFormatInput={'IcebergInput': {'MetadataOperation': 'CREATE', 'Version': '2'}}) and a worker role Glue can assume.
3. Create a second role whose IAM policy allows glue:CreateTableOptimizer, glue:GetTableOptimizer, glue:DeleteTableOptimizer, glue:GetTable, glue:GetDatabase, glue:UpdateTable, lakeformation:GetDataAccess and iam:PassRole on the worker role, and assume it with STS. Grant it NOTHING in Lake Formation.
4. As that assumed role call glue.create_table_optimizer(CatalogId=account, DatabaseName=db, TableName=table, Type='retention' (or 'orphan_file_deletion'), TableOptimizerConfiguration={'roleArn': worker_arn, 'enabled': True, ...}).
   AWS: AccessDeniedException "Insufficient Lake Formation permission(s): Required Describe on <table> (Service: ...)" and a following get_table_optimizer is EntityNotFoundException. Emulator: HTTP 200, empty body, and the optimizer reads back.
5. lakeformation.grant_permissions(Principal={'DataLakePrincipalIdentifier': op_arn}, Resource={'Table': {'DatabaseName': db, 'Name': table}}, Permissions=['ALTER']) and repeat step 4 — AWS now accepts it.
