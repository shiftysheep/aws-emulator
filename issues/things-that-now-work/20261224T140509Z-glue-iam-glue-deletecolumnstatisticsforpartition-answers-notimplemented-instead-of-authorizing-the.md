Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__iam.delete-column-statistics-for-partition-with-delete-partition-only-denied-until-update-partition-granted
Issue-Key: glue__iam.delete-column-statistics-for-partition-with-delete-partition-only-denied-until-update-partition-granted|run#23|AssertionError|assert (code, clause) == ("AccessDeniedException",
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: ea1a63388f2a191f50a43fe2477aea020a90f590

# Glue DeleteColumnStatisticsForPartition answers NotImplemented instead of authorizing the call as glue:UpdatePartition and deleting the partition column statistics

> _Note: this issue was identified against the code base at commit `ea1a63388f2a191f50a43fe2477aea020a90f590`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteColumnStatisticsForPartition

## Description
Cause 1 of 1: DeleteColumnStatisticsForPartition is never served — the call is refused with error code 'NotImplemented', so neither its authorization nor its effect on the stored partition column statistics exists.

AWS: Smithy (com.amazonaws.glue#DeleteColumnStatisticsForPartition) models input ColumnName, DatabaseName, PartitionValues and TableName as required (plus optional CatalogId) and declares exactly these errors: EntityNotFoundException (400), GlueEncryptionException (400), InternalServiceException (500), InvalidInputException (400), OperationTimeoutException (400) — 'NotImplemented' is not among them. Its doc reads 'Delete the partition column statistics of a column. The Identity and Access Management (IAM) permission required for this operation is DeletePartition.' Recorded behavior refines that: AWS authorizes this operation as glue:UpdatePartition on the account's catalog. A caller holding glue:GetPartition, glue:DeletePartition and glue:DeleteColumnStatisticsForPartition on the catalog, the database and the table (and nothing else) is refused with AccessDeniedException whose message is 'User: <principal arn of the calling session> is not authorized to perform: glue:UpdatePartition on resource: arn:aws:glue:<region>:<account>:catalog because no identity-based policy allows the glue:UpdatePartition action'. The fixed text is 'User: ' / ' is not authorized to perform: ' / ' on resource: ' / ' because no identity-based policy allows the ' / ' action'; the variable parts are the caller's session ARN (from the request credential) and the action name glue:UpdatePartition with the account's catalog ARN (from the request's region and account) — the action name and resource are the requirement, the session ARN and policy-type wording vary per run. The statistics survive that refusal. Once glue:UpdatePartition is added to the same policy the identical call succeeds (HTTP 200), GetColumnStatisticsForPartition for that column then returns an empty ColumnStatisticsList with the column reported under Errors, and the partition itself is still readable by GetPartition.

Emulator: the call is refused with error code 'NotImplemented' (the handler is a scaffold stub that answers HTTP 501 for every caller, whatever its IAM policy). The refusal carries no 'is not authorized to perform: ' clause at all, so the check's extracted authorization clause is the empty string: 'a caller holding DeletePartition and DeleteColumnStatisticsForPartition was answered 'NotImplemented', denying '''. Nothing downstream is reachable: the permitted twin caller cannot delete the statistics either, so the stored statistics are never removed.

Why: a client deleting a column's partition statistics gets an unmodeled error code with HTTP 501, which no AWS SDK retry or error-handling path expects for this operation; it cannot be distinguished from an authorization problem, and the statistics are silently never deleted. Any caller probing its own permissions on this operation sees 'NotImplemented' where AWS tells it exactly which action (glue:UpdatePartition) is missing.

Fix: the DeleteColumnStatisticsForPartition handler — its IAM authorization step (authorize as glue:UpdatePartition on the catalog ARN and refuse with AccessDeniedException in AWS's wording) and the column-statistics state it must mutate for the permitted caller, leaving the partition itself intact.

Traces: glue__iam.delete-column-statistics-for-partition-with-delete-partition-only-denied-until-update-partition-granted. The stub lives at services/service-com-amazonaws-glue-awsglue/src/ops/delete_column_statistics_for_partition.rs (the handle body returns crate::scaffolded::Scaffolded::not_implemented at line 168, under the '//! SCAFFOLDED, NOT IMPLEMENTED' marker at line 4). The suite did NOT mark this failure as blocked-by-an-unimplemented-operation and no open issue names this operation (open issue 20261216T225108Z-glue-iam-glue-ignores-iam-authorization-including-iam-passrole-and.md covers Glue ignoring IAM authorization on operations that ARE served and does not carry this check's replay key).

## Evidence
Expected (AWS): delete_column_statistics_for_partition(DatabaseName, TableName, PartitionValues=['2026-01-05'], ColumnName='amount') by a session allowed only glue:GetPartition + glue:DeletePartition + glue:DeleteColumnStatisticsForPartition is refused with Error.Code 'AccessDeniedException' and Error.Message '... is not authorized to perform: glue:UpdatePartition on resource: arn:aws:glue:<region>:<account>:catalog because ...'; the amount statistics still read (MinimumValue 0.5, MaximumValue 99.5, NumberOfDistinctValues 12). After glue:UpdatePartition is granted, the same call returns 200, GetColumnStatisticsForPartition returns ColumnStatisticsList [] with Errors ['amount'], and GetPartition still returns the partition.

Actual (emulator): the refusal's Error.Code is 'NotImplemented' and its message contains no authorization clause. Suite report: [mismatch] glue__iam.delete-column-statistics-for-partition-with-delete-partition-only-denied-until-update-partition-granted — 'AssertionError: a caller holding DeletePartition and DeleteColumnStatisticsForPartition was answered 'NotImplemented', denying '''.

## Steps to Reproduce
1. CreateDatabase, then CreateTable 'payments' with PartitionKeys [{Name: day, Type: string}] and a column 'amount' (double), then CreatePartition with Values ['2026-01-05'].
2. UpdateColumnStatisticsForPartition for that partition with a DOUBLE ColumnStatistics for 'amount'.
3. Create a role allowed glue:GetPartition, glue:DeletePartition and glue:DeleteColumnStatisticsForPartition on [catalog, database/<db>, table/<db>/payments]; AssumeRole it and confirm GetPartition works.
4. Call DeleteColumnStatisticsForPartition(DatabaseName=<db>, TableName=payments, PartitionValues=['2026-01-05'], ColumnName='amount') as that session. Observed: Error.Code 'NotImplemented' (HTTP 501). Expected: AccessDeniedException naming glue:UpdatePartition on arn:aws:glue:<region>:<account>:catalog.
5. Grant glue:UpdatePartition to a twin role and repeat: expected HTTP 200 with the statistics gone and the partition kept; observed the same 'NotImplemented'.
