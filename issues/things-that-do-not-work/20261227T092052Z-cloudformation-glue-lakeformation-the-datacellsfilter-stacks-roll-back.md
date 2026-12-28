Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__glue__lakeformation.deploy-cfn-lakeformation-datacellsfilter-round-trip-and-delete cloudformation__glue__lakeformation.deploy-cfn-lakeformation-datacellsfilter-missing-row-filter-rolled-back
Issue-Key: cloudformation__glue__lakeformation.deploy-cfn-lakeformation-datacellsfilter-round-trip-and-delete|run#12|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__glue__lakeformation.deploy-cfn-lakeformation-datacellsfilter-missing-row-filter-rolled-back|failed_reason#12|AssertionError|assert len(rows) == 1, f"expected one {status} row for {logical_id}, got {rows!r}"
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.glue#AWSGlue com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# cloudformation__glue__lakeformation: the DataCellsFilter stacks roll back on their AWS::S3::Bucket, so neither the filter round-trip nor the missing-row-filter rejection is ever graded

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — both AWS::LakeFormation::DataCellsFilter deploy checks fail because the stack's AWS::S3::Bucket resource ends CREATE_FAILED and CloudFormation rolls the stack back before the Filter resource is ever attempted. Failing checks: cloudformation__glue__lakeformation.deploy-cfn-lakeformation-datacellsfilter-round-trip-and-delete (reports the events directly: [('Bucket','CREATE_FAILED'), ('Db','CREATE_COMPLETE'), ('Bucket','DELETE_COMPLETE'), ('Db','DELETE_COMPLETE'), (<stack>,'ROLLBACK_COMPLETE')]) and .deploy-cfn-lakeformation-datacellsfilter-missing-row-filter-rolled-back (fails asserting "expected one CREATE_FAILED row for Filter, got []" — the stack does roll back, but on the bucket, so the Filter resource records no CREATE_FAILED at all).

AWS: CloudFormation creates an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that region; it succeeds and the resource reaches CREATE_COMPLETE, after which the Glue database, table and the DataCellsFilter are attempted — and a DataCellsFilter declared with neither RowFilter.AllRowsWildcard nor a FilterExpression is the resource CloudFormation reports CREATE_FAILED. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket `PUT /{Bucket}` declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of the operation — it is S3's unmodeled 400 signing refusal, raised only when the Authorization header's credential-scope region is not the region the addressed endpoint serves. Message class as S3 words it: fixed text `The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'`.

Emulator: the `Bucket` resource is CREATE_FAILED and the stack rolls back. The reason is not printed by these two checks, but the identical AWS::S3::Bucket refusal is printed verbatim by sibling groups in this same replay: HTTP 400 AuthorizationHeaderMalformed, "the region 'us-west-2' is wrong; expecting 'us-east-1'", wrapped by the resource handler, with the rollback's DeleteBucket refused the same way. Hypothesis: the Bucket CREATE_FAILED recorded by the round-trip check has that same cause, since direct S3 CreateBucket from the checks' own session succeeds in this run and only the CloudFormation-internal S3 call is refused. Consequence to re-check after the fix: once the bucket creates, the missing-row-filter check's real subject — that the Filter resource itself is the one CloudFormation reports CREATE_FAILED — becomes gradeable for the first time and may still diverge.

Why: a client cannot deploy a Lake Formation data-cells filter over a Glue table whose data lives in a stack-owned bucket, and the negative case is actively misleading: the stack rolls back for a signing error instead of for the filter property AWS rejects, so an operator reading the events never learns the row filter was the problem.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and S3's request-authorization region check must agree on the region this deployment serves — sign and address S3 in the stack's own region, and stop demanding us-east-1 in the authorization path.

Traces: the two check ids in trace_ids.

## Evidence
Expected (AWS): the Bucket and Db reach CREATE_COMPLETE; the round-trip stack reaches CREATE_COMPLETE and its DataCellsFilter round-trips and deletes, and the malformed-filter stack rolls back with exactly one CREATE_FAILED event for the `Filter` resource.

Actual (emulator):
  .deploy-cfn-lakeformation-datacellsfilter-round-trip-and-delete -> AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket', 'CREATE_FAILED'), ('Db', 'CREATE_COMPLETE'), ('Bucket', 'DELETE_COMPLETE'), ('Db', 'DELETE_COMPLETE'), ('sim2real-behav-cfn-lfdcf-<id>', 'ROLLBACK_COMPLETE')]
  .deploy-cfn-lakeformation-datacellsfilter-missing-row-filter-rolled-back -> AssertionError: expected one CREATE_FAILED row for Filter, got []

The AWS::S3::Bucket reason, printed verbatim by sibling checks in the same replay:
  'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)'
Fixed text: "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; region tokens, ids and stack names are per-run values.

Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409].

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region.
2. CreateStack with a template of AWS::S3::Bucket + AWS::Glue::Database + AWS::Glue::Table + AWS::LakeFormation::DataCellsFilter.
3. Poll DescribeStacks to terminal: ROLLBACK_COMPLETE; DescribeStackEvents shows Bucket CREATE_FAILED and no event at all for the Filter resource.
4. Read the Bucket event's ResourceStatusReason: an S3 400 AuthorizationHeaderMalformed region mismatch.
5. Replay the two checks in trace_ids.
