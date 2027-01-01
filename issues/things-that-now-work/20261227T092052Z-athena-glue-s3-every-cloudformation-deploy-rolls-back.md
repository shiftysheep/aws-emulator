Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__glue__s3.deploy-cfn-athena-workgroup-enforce-configuration-positive athena__glue__s3.deploy-cfn-athena-workgroup-output-location-s3-positive athena__glue__s3.deploy-cfn-glue-crawler-missing-s3-bucket-policy-negative athena__glue__s3.deploy-cfn-glue-crawler-role-trust-policy-positive athena__glue__s3.deploy-cfn-glue-database-table-s3-location-positive athena__glue__s3.deploy-cfn-glue-job-role-missing-s3-write-permission-negative athena__glue__s3.deploy-cfn-stack-update-glue-table-schema-positive athena__glue__s3.e2e-athena-table-cloudfront-logs-lifecycle athena__glue__s3.e2e-create-athena-tables-from-s3-lifecycle
Issue-Key: athena__glue__s3.deploy-cfn-athena-workgroup-enforce-configuration-positive|_deploy_cfn#4|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: athena__glue__s3.deploy-cfn-athena-workgroup-output-location-s3-positive|_deploy_cfn#4|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: athena__glue__s3.deploy-cfn-glue-crawler-missing-s3-bucket-policy-negative|_deploy_cfn#9|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}: {reasons}")
Issue-Key: athena__glue__s3.deploy-cfn-glue-crawler-role-trust-policy-positive|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}: {reasons}")
Issue-Key: athena__glue__s3.deploy-cfn-glue-database-table-s3-location-positive|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: athena__glue__s3.deploy-cfn-glue-job-role-missing-s3-write-permission-negative|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: athena__glue__s3.deploy-cfn-stack-update-glue-table-schema-positive|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: athena__glue__s3.e2e-athena-table-cloudfront-logs-lifecycle|phase#12|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: athena__glue__s3.e2e-create-athena-tables-from-s3-lifecycle|phase#10|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# athena__glue__s3: every CloudFormation deploy rolls back — the template's AWS::S3::Bucket is refused by the emulator's own S3 with 400 AuthorizationHeaderMalformed ("the region 'us-west-2' is wrong; expecting 'us-east-1'")

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — a CloudFormation-managed AWS::S3::Bucket cannot be created, so every deploy-based check under this service heading ends ROLLBACK_COMPLETE before the Athena workgroup / Glue crawler / Glue table behavior it grades is ever reached. Failing checks: athena__glue__s3.deploy-cfn-athena-workgroup-enforce-configuration-positive, .deploy-cfn-athena-workgroup-output-location-s3-positive, .deploy-cfn-glue-crawler-missing-s3-bucket-policy-negative, .deploy-cfn-glue-crawler-role-trust-policy-positive, .deploy-cfn-glue-database-table-s3-location-positive, .deploy-cfn-glue-job-role-missing-s3-write-permission-negative, .deploy-cfn-stack-update-glue-table-schema-positive, .e2e-athena-table-cloudfront-logs-lifecycle, .e2e-create-athena-tables-from-s3-lifecycle. Two of them print the resource reason verbatim and it names the bucket; the other seven report only the terminal status, and every one of these templates declares a data/results bucket that the workgroup, crawler, job or table depends on.

AWS: CloudFormation creates an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that same region; it succeeds and the resource reaches CREATE_COMPLETE. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket `PUT /{Bucket}` declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of the operation — it is S3's unmodeled 400 signing refusal, raised only when the Authorization header's credential-scope region differs from the region the addressed endpoint serves, which never happens for CloudFormation's own CreateBucket. Message class as S3 words it: fixed text `The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'`, with both region tokens taken from the request and the endpoint.

Emulator: the bucket resource is answered CREATE_FAILED with HTTP 400 / AuthorizationHeaderMalformed wrapped by the resource handler, the stack rolls back to ROLLBACK_COMPLETE, and the rollback's own DeleteBucket is refused by the same mismatch ("the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..."), so the bucket is also left behind. Direct S3 calls from the checks' own session in the same run succeed, so the CloudFormation resource provider and the S3 authorization check disagree about which region this endpoint serves. For the negative checks this additionally masks the behavior under test: athena__glue__s3.deploy-cfn-glue-crawler-missing-s3-bucket-policy-negative and .deploy-cfn-glue-job-role-missing-s3-write-permission-negative do see a rollback, but for the bucket's signing reason, so the missing-bucket-policy and missing-s3:PutObject rejections they exist to grade are never attempted.

Why: no Athena/Glue estate whose results location, crawler target, job script or table location lives in a stack-owned bucket can be deployed through CloudFormation at all; positive scenarios cannot stand the estate up, and negative scenarios report the right terminal status for an entirely wrong cause, telling an operator the request was mis-signed instead of which resource property AWS rejected.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and the S3 handler's authorization-header region check must agree on the region this deployment serves — the provider must address and sign S3 in the stack's own region, and the S3 request-authorization path must accept that region rather than a hard-coded us-east-1.

Traces: the nine check ids in trace_ids; the verbatim resource reason comes from .deploy-cfn-glue-crawler-missing-s3-bucket-policy-negative and .deploy-cfn-glue-crawler-role-trust-policy-positive.

## Evidence
Expected (AWS): the stack's AWS::S3::Bucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE (positive checks) or fails on the property actually under test (negative checks).

Actual (emulator), athena__glue__s3.deploy-cfn-glue-crawler-missing-s3-bucket-policy-negative:
  AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE: ['DataBucket: Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (...)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)']
Same reason, same DataBucket resource, in .deploy-cfn-glue-crawler-role-trust-policy-positive.

The other seven report only the terminal status:
  .deploy-cfn-athena-workgroup-enforce-configuration-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  .deploy-cfn-athena-workgroup-output-location-s3-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  .deploy-cfn-glue-database-table-s3-location-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  .deploy-cfn-glue-job-role-missing-s3-write-permission-negative -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  .deploy-cfn-stack-update-glue-table-schema-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  .e2e-athena-table-cloudfront-logs-lifecycle -> AssertionError: [phase 1/6 deploy] stack sim2real-cfll-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE
  .e2e-create-athena-tables-from-s3-lifecycle -> AssertionError: [phase 1/7 deploy] stack sim2real-ctas-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE

In the quoted message the fixed text is "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; the region tokens, request ids, request token, stack and bucket names are per-run values, not requirements.

Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409]; AuthorizationHeaderMalformed is not among them.

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region (the suite replays us-west-2).
2. CreateStack with a template whose first resource is `{"DataBucket": {"Type": "AWS::S3::Bucket"}}` and whose Athena workgroup / Glue crawler / Glue table resources reference it.
3. Poll DescribeStacks to a terminal status: ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. DescribeStackEvents: the bucket's CREATE_FAILED ResourceStatusReason wraps an S3 400 AuthorizationHeaderMalformed ("the region '<signed>' is wrong; expecting '<expected>'"), and the rollback's DeleteBucket is refused identically, leaving the bucket behind.
5. Call S3 CreateBucket directly with the same session/region: it succeeds.
6. Replay the nine checks in trace_ids.
