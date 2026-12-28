Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__glue__iam__s3.deploy-gjwr-redeploy-whole-stack-to-expected-region-then-retire-the-misdeployed-one cloudformation__glue__iam__s3.deploy-gjwr-redeploy-with-region-free-role-name-rejected
Issue-Key: cloudformation__glue__iam__s3.deploy-gjwr-redeploy-whole-stack-to-expected-region-then-retire-the-misdeployed-one|run#8|AssertionError|assert new["status"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation__glue__iam__s3.deploy-gjwr-redeploy-with-region-free-role-name-rejected|run#18|AssertionError|assert ok["status"] == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# cloudformation__glue__iam__s3: both Glue-job-with-role redeploy stacks end ROLLBACK_COMPLETE, so the region-qualified role-name contract is never graded

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — the Glue-job-with-role (gjwr) stacks cannot be created in us-west-2: both the redeploy-to-the-expected-region check and its region-free-role-name control end ROLLBACK_COMPLETE, so neither the successful redeploy nor the rejection of a region-free role name is ever observed. These two checks are NOT the ones owned by open issue 20261115T131642Z-cloudformation-glue-iam-s3-an-aws-glue-table.md (the table-optimizer pair). Failing checks: cloudformation__glue__iam__s3.deploy-gjwr-redeploy-whole-stack-to-expected-region-then-retire-the-misdeployed-one, cloudformation__glue__iam__s3.deploy-gjwr-redeploy-with-region-free-role-name-rejected.

AWS: CloudFormation creates an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that region; the resource reaches CREATE_COMPLETE and a stack redeployed into us-west-2 while a us-east-1 copy stands reaches CREATE_COMPLETE. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket `PUT /{Bucket}` declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of the operation — it is S3's unmodeled 400 signing refusal, raised only when the Authorization header's credential-scope region is not the region the addressed endpoint serves. Message class as S3 words it: fixed text `The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'`.

Emulator: both stacks reach ROLLBACK_COMPLETE. Neither check prints resource events, but the sibling checks under the same heading that DO print them show the stack's `Bucket` resource as the one that fails ([('Bucket','CREATE_FAILED'), ('Db','CREATE_COMPLETE'), ...]), and groups across this whole replay print the reason verbatim: HTTP 400 AuthorizationHeaderMalformed, "the region 'us-west-2' is wrong; expecting 'us-east-1'", wrapped by the resource handler, with the rollback's DeleteBucket refused the same way. Hypothesis for these two specifically: the stack's script/data bucket is the failing resource, for that same signing mismatch; direct S3 calls from the checks' own session succeed in this run, so only the CloudFormation-internal S3 call is refused.

Why: the whole point of these checks — that an operator can retire a misdeployed stack by redeploying the whole estate into the expected region, and that a region-free role name is refused — is unobservable, because no stack in the target region can be created at all. A client is told its deployment request was mis-signed instead of being told what is wrong with its template.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and S3's request-authorization region check must agree on the region this deployment serves — sign and address S3 in the stack's own region, and stop demanding us-east-1.

Traces: the two check ids in trace_ids.

## Evidence
Expected (AWS): the redeploy into us-west-2 reaches CREATE_COMPLETE while the us-east-1 copy stands; the control redeploy carrying a region-qualified role name likewise creates, and only the region-free role name is rejected.

Actual (emulator):
  cloudformation__glue__iam__s3.deploy-gjwr-redeploy-whole-stack-to-expected-region-then-retire-the-misdeployed-one -> AssertionError: redeploying stack 'sim2real-gjwr-fix-<id>' in us-west-2 while the us-east-1 copy stands ended 'ROLLBACK_COMPLETE'
  cloudformation__glue__iam__s3.deploy-gjwr-redeploy-with-region-free-role-name-rejected -> AssertionError: the control redeploy with a region-qualified role name ended 'ROLLBACK_COMPLETE'

Sibling stacks under the same heading that do print events name the bucket as the failing resource:
  AssertionError: control stack ended 'ROLLBACK_COMPLETE': [('Bucket', 'CREATE_FAILED'), ('Db', 'CREATE_COMPLETE'), ('Bucket', 'DELETE_COMPLETE'), ('Db', 'DELETE_COMPLETE'), (<stack>, 'ROLLBACK_COMPLETE')]
and the reason, printed elsewhere in the same replay:
  'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, ...)" (HandlerErrorCode: InvalidRequest)'
Fixed text: "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; region tokens, ids and stack names are per-run values.

Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409].

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region (the suite replays us-west-2).
2. CreateStack with the gjwr template (AWS::S3::Bucket + AWS::IAM::Role + AWS::Glue::Job referencing both), with a region-qualified role name.
3. Poll DescribeStacks to terminal: ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. DescribeStackEvents: the bucket resource is CREATE_FAILED with an S3 400 AuthorizationHeaderMalformed region mismatch.
5. Replay the two checks in trace_ids.
